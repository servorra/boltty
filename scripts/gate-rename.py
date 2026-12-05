#!/usr/bin/env python3
"""Gates R1 to R5: the window's command, package and crate folder are boltty-gui, and its old name stays as a link.

Usage: gate-rename.py [--only R1,R4,...] [--stage DIR [--stage-git DIR]] [--fault NAME] [--keep]

  R1 crate     crates/boltty-gui holds the package boltty-gui with the binary boltty-gui; the old folder is gone; the
               workspace lists the new one; Cargo.lock holds boltty-gui and not the old package.
  R2 old name  no tracked path and no line of a tracked text file holds the old name (boltty, a hyphen or underscore,
               gpui, in any case), except the allow-list below.
  R3 new name  the documents, the hook's usage text, the window and the gate harness that named the window say
               boltty-gui.
  R4 package   both PKGBUILDs' build() line builds the release into target/pkg and their package() stages into
               target/pkg/rename-stage. In each staged root: usr/bin/boltty-gui is an executable ELF file;
               usr/bin/<old name> is a link whose target is exactly "boltty-gui"; no other path holds "gpui"; the
               app-menu entry's one Exec line is "Exec=boltty-gui" and it passes desktop-file-validate; the AppStream
               metadata provides the binary boltty-gui and passes appstreamcli validate; no staged text names the old
               command. Nothing else is renamed: usr/bin holds exactly boltty, boltty-gui and the old name's link;
               usr/bin/boltty is still a program file of its own (not a link, not a copy of boltty-gui); the app-menu
               entry keeps Name=Boltty, Icon=boltty and StartupWMClass=boltty; the AppStream metadata keeps the id
               com.servorra.Boltty and the launchable boltty.desktop, and names its developer with exactly one
               <developer id="com.servorra"> element whose one child is <name>Servorra LLC</name> (Marc,
               2026-12-05, Y177 A).
  R5 both run  for boltty-gui and for the old name, from the staged root, in a private home on a private display: the
               window opens, a command typed in it runs, the session server it started is the staged boltty-gui;
               `--server --socket` starts a server that takes a connection; `--print-defaults` prints the same JSON
               object under both names; the window's X11 class (WM_CLASS) is "boltty", "boltty", the application id
               the app-menu entry's StartupWMClass names.

The allow-list, fixed before the run (file, line, reason):
  CHANGELOG.md                       any line: past entries are history, and the rename's own entry names the old name.
  packaging/arch/PKGBUILD,           the one `ln -s boltty-gui ...` line: it installs the old name as a link.
  packaging/arch-git/PKGBUILD
  docs/release-linux.md              the sentence "<old name>, the window's old name, is installed as a link to
                                     `boltty-gui`": it tells users that hooks and launchers keep working.
Apart from these, the environment variable BOLTTY_GPUI_BIN keeps its name, since launch scripts and gates set it.

--stage DIR checks an already staged package root of packaging/arch in place of building one (to prove the gate);
--stage-git DIR adds the staged root of packaging/arch-git to it.

Prints one "PASS Rn name" or "FAIL Rn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults,
made by the gate itself on a copy of the staged root, each failing only the checks listed:
  stray-name (a script naming the old command)  R2      link-missing   R4 R5
  link-is-a-copy (the window then starts its server from the copy)  R4 R5
  exec-is-old (the app-menu entry)              R4      no-provides (the AppStream metadata)      R4
  drops-old-boltty (usr/bin/boltty gone)        R4      renames-app-id (the AppStream id)         R4
  renames-icon (the entry's Icon)               R4      renames-wm-class (its StartupWMClass)     R4
  arch-git-link-missing (only the arch-git root loses the old name's link)                         R4
  no-developer (the AppStream metadata's developer element taken out)                              R4
  window-class-renamed (the open window's class is set to boltty-gui)                              R5
That last one stands in for a changed application id in the window's code, which the gate cannot make without a
build; to see R5 catch a build with another id, stage it and give it with --stage.
A fault is made in every staged root unless its name starts with "arch-git-"; such a fault needs both roots.
"""

import filecmp
import json
import os
import re
import shlex
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import tomllib
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
# Spelled in two parts, so a search and replace of the old name leaves this gate able to look for it.
OLD_NAME = "-".join(("boltty", "gpui"))  # noqa: FLY002
NEW_NAME = "boltty-gui"
OLD = re.compile(r"boltty[-_]gpui", re.IGNORECASE)
KEPT_ENV = "BOLTTY_GPUI_BIN"
LINK_LINE = rf'^\s*ln -s {NEW_NAME} "\$pkgdir/usr/bin/{OLD_NAME}"$'
ALLOWED = (
    ("CHANGELOG.md", r""),
    ("packaging/arch/PKGBUILD", LINK_LINE),
    ("packaging/arch-git/PKGBUILD", LINK_LINE),
    ("docs/release-linux.md", rf"`{OLD_NAME}`, the window's old name, is installed as a link to `{NEW_NAME}`"),
)
MUST_NAME_NEW = (
    "docs/agent-api.md",
    "docs/agent-pane.md",
    "docs/compose-api.md",
    "docs/getting-started.md",
    "docs/release-linux.md",
    f"crates/{NEW_NAME}/src/hook.rs",
    f"crates/{NEW_NAME}/src/main.rs",
    "scripts/window-chrome/chrome_harness.py",
    "scripts/gate-window-chrome.sh",
)
# What the rename leaves alone, as the packaging had it before.
KEPT_ENTRY = {"Name": "Boltty", "Icon": "boltty", "StartupWMClass": "boltty"}
KEPT_ID = "com.servorra.Boltty"
KEPT_LAUNCHABLE = "boltty.desktop"
DEVELOPER_ID, DEVELOPER_NAME = "com.servorra", "Servorra LLC"
KEPT_CLASS = 'WM_CLASS(STRING) = "boltty", "boltty"'
CRATES = ("boltty-git", "boltty-state", "boltty-core", "boltty-api", "boltty", NEW_NAME)
PACKAGES = ("arch", "arch-git")
CONFIG = {
    "restore_layout": False,
    "new_window_panes": 1,
    "startup_animation": False,
    "history": False,
    "animations": False,
    "cursor_blink": "off",
}
NAMES = {"R1": "crate", "R2": "old-name", "R3": "new-name", "R4": "package", "R5": "both-run"}
FAULTS = {
    "stray-name": ("R2",),
    "link-missing": ("R4", "R5"),
    "link-is-a-copy": ("R4", "R5"),
    "exec-is-old": ("R4",),
    "no-provides": ("R4",),
    "drops-old-boltty": ("R4",),
    "renames-app-id": ("R4",),
    "renames-icon": ("R4",),
    "renames-wm-class": ("R4",),
    "arch-git-link-missing": ("R4",),
    "no-developer": ("R4",),
    "window-class-renamed": ("R5",),
}

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


FAULT = arg("--fault")
ONLY = set(filter(None, arg("--only", "").split(",")))
STAGE = arg("--stage")
STAGE_GIT = arg("--stage-git")
KEEP = "--keep" in ARGS
TMP = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or "/tmp"
LOCK = os.environ.get("BOLTTY_BUILD_LOCK") or f"{TMP}/boltty-build.lock"
TARGET = ROOT / "target/pkg"


class Broken(Exception):
    """A step that a check needs did not work; the message says which."""


def run(command, **options):
    done = subprocess.run(command, capture_output=True, text=True, check=False, **options)
    if done.returncode:
        lines = (done.stdout + done.stderr).strip().splitlines()
        first = next((line for line in lines if line.startswith("error")), lines[-1] if lines else "no output")
        raise Broken(f"{shlex.join(map(str, command))[:160]}: exit {done.returncode}: {first.strip()[:300]}")
    return done.stdout


# ---------------------------------------------------------------- the tree


def toml(path):
    try:
        return tomllib.loads((ROOT / path).read_text(encoding="utf-8"))
    except FileNotFoundError:
        return {}


def r1():
    wrong = []
    manifest = toml(f"crates/{NEW_NAME}/Cargo.toml")
    name = manifest.get("package", {}).get("name")
    binaries = [b.get("name") for b in manifest.get("bin", [])]
    if name != NEW_NAME or binaries != [NEW_NAME]:
        wrong.append(f"crates/{NEW_NAME}: package {name!r}, binaries {binaries}")
    if (ROOT / "crates" / OLD_NAME).exists():
        wrong.append("the old crate folder is still there")
    members = toml("Cargo.toml").get("workspace", {}).get("members", [])
    if f"crates/{NEW_NAME}" not in members or f"crates/{OLD_NAME}" in members:
        wrong.append("the workspace does not list the new folder in place of the old")
    locked = {package.get("name") for package in toml("Cargo.lock").get("package", [])}
    if NEW_NAME not in locked or OLD_NAME in locked:
        wrong.append(f"Cargo.lock holds {NEW_NAME}: {NEW_NAME in locked}, the old package: {OLD_NAME in locked}")
    return wrong


def allowed(path, line):
    return any(path == name and re.search(pattern, line) for name, pattern in ALLOWED)


def old_name_lines():
    """Every (path, line number, text) of a tracked text file that holds the old name and is not allowed."""
    done = subprocess.run(
        ["git", "-C", str(ROOT), "grep", "-z", "-n", "-I", "-i", "-E", "boltty[-_]gpui"],
        capture_output=True,
        check=False,
    )
    if done.returncode not in (0, 1):
        raise Broken(f"git grep: {done.stderr.decode(errors='replace').strip()[:200]}")
    found = []
    for entry in done.stdout.decode(errors="replace").splitlines():
        path, number, line = entry.split("\0", 2)
        if OLD.search(line.replace(KEPT_ENV, "")) and not allowed(path, line):
            found.append((path, number, line))
    return found


def r2():
    paths = [p for p in run(["git", "-C", str(ROOT), "ls-files", "-z"]).split("\0") if OLD.search(p)]
    lines = old_name_lines()
    if FAULT == "stray-name" and not allowed("scripts/example.sh", f"exec {OLD_NAME} --server"):
        lines.append(("scripts/example.sh", "1", f"exec {OLD_NAME} --server"))
    wrong = []
    if paths:
        wrong.append(f"{len(paths)} tracked paths hold the old name, first {paths[0]}")
    if lines:
        shown = "; ".join(f"{path}:{number}" for path, number, _ in lines[:6])
        wrong.append(f"{len(lines)} lines name the old command in {len({p for p, _, _ in lines})} files: {shown}")
    return wrong


def r3():
    missing = []
    for path in MUST_NAME_NEW:
        file = ROOT / path
        if not file.is_file() or NEW_NAME not in file.read_text(encoding="utf-8"):
            missing.append(path)
    return [f"not saying {NEW_NAME}: {', '.join(missing)}"] if missing else []


# ---------------------------------------------------------------- the package


def build_line():
    """The cargo build line of the PKGBUILDs' build(), which both must share."""
    found = {}
    for name in PACKAGES:
        text = (ROOT / "packaging" / name / "PKGBUILD").read_text(encoding="utf-8")
        found[name] = next((line.strip() for line in text.splitlines() if line.strip().startswith("cargo build ")), "")
    if len(set(found.values())) != 1 or not all(found.values()):
        raise Broken(f"the PKGBUILDs' cargo build lines differ: {found}")
    return shlex.split(found[PACKAGES[0]])


def build():
    command = build_line()
    env = {**os.environ, "CARGO_TARGET_DIR": str(TARGET)}
    env.pop("BOLTTY_CONTROL_FAULT", None)
    clean = ["cargo", "clean", "--release", *(part for crate in CRATES for part in ("-p", crate))]
    # Cleaned first and under one lock, so no other tree's build of these crates is taken for this one's.
    script = f"{shlex.join(clean)} >/dev/null 2>&1 || true; exec {shlex.join(command)}"
    run(["flock", LOCK, "bash", "-c", script], cwd=ROOT, env=env)


def package(name, work):
    """Runs one PKGBUILD's package() on this tree and returns the staged root."""
    folder = ROOT / "packaging" / name
    source = work / f"src-{name}"
    source.mkdir()
    if name == "arch":
        # The release tarball's layout: the tree under <name>-<version>, built into its target/.
        label = run(["bash", "-c", 'source "$1" && echo "$pkgname-$pkgver"', "_", str(folder / "PKGBUILD")]).strip()
        (source / label).mkdir()
        for entry in ROOT.iterdir():
            if entry.name != "target":
                (source / label / entry.name).symlink_to(entry)
        (source / label / "target").symlink_to(TARGET)
    else:
        (source / "boltty").symlink_to(ROOT)
    staged = TARGET / "rename-stage" / name
    shutil.rmtree(staged, ignore_errors=True)
    staged.mkdir(parents=True)
    script = 'set -e; startdir="$1" srcdir="$2" pkgdir="$3"; source "$startdir/PKGBUILD"; cd "$srcdir"; package'
    env = {**os.environ, "CARGO_TARGET_DIR": str(TARGET)}
    run(["bash", "-c", script, "_", str(folder), str(source), str(staged)], env=env)
    return staged


def planted(name, staged, work):
    """The staged root of packaging/`name` with this run's fault made in a copy of it, where the fault is for it."""
    elsewhere = FAULT in ("stray-name", "window-class-renamed")  # made in the tree check or on the open window
    other_root = bool(FAULT) and FAULT.startswith("arch-git-") and name != "arch-git"
    if FAULT not in FAULTS or elsewhere or other_root:
        return staged
    copy = Path(tempfile.mkdtemp(prefix="fault-", dir=work)) / "root"
    shutil.copytree(staged, copy, symlinks=True)
    old = copy / "usr/bin" / OLD_NAME
    desktop = copy / "usr/share/applications/boltty.desktop"
    metainfo = copy / "usr/share/metainfo/com.servorra.Boltty.metainfo.xml"
    if FAULT in ("link-missing", "arch-git-link-missing"):
        old.unlink()
    elif FAULT == "link-is-a-copy":
        old.unlink()
        shutil.copy2(copy / "usr/bin" / NEW_NAME, old)
    elif FAULT == "exec-is-old":
        text = desktop.read_text(encoding="utf-8")
        desktop.write_text(re.sub(r"(?m)^Exec=.*$", f"Exec={OLD_NAME}", text), encoding="utf-8")
    elif FAULT == "no-provides":
        text = metainfo.read_text(encoding="utf-8")
        metainfo.write_text(re.sub(r"(?s)\s*<provides>.*?</provides>", "", text), encoding="utf-8")
    elif FAULT == "no-developer":
        text = metainfo.read_text(encoding="utf-8")
        metainfo.write_text(re.sub(r"(?s)\s*<developer\b.*?</developer>", "", text), encoding="utf-8")
    elif FAULT == "drops-old-boltty":
        (copy / "usr/bin/boltty").unlink()
    elif FAULT == "renames-app-id":
        text = metainfo.read_text(encoding="utf-8")
        metainfo.write_text(text.replace(f"<id>{KEPT_ID}</id>", f"<id>{KEPT_ID}Gui</id>"), encoding="utf-8")
    elif FAULT in ("renames-icon", "renames-wm-class"):
        key = "Icon" if FAULT == "renames-icon" else "StartupWMClass"
        text = desktop.read_text(encoding="utf-8")
        desktop.write_text(re.sub(rf"(?m)^{key}=.*$", f"{key}={NEW_NAME}", text), encoding="utf-8")
    return copy


def is_program(path):
    """Whether `path` is an executable ELF file of its own, not a link."""
    if path.is_symlink() or not path.is_file() or not os.access(path, os.X_OK):
        return False
    with path.open("rb") as stream:
        return stream.read(4) == b"\x7fELF"


def package_faults(root):
    wrong = []
    new = root / "usr/bin" / NEW_NAME
    old = root / "usr/bin" / OLD_NAME
    other = root / "usr/bin/boltty"
    if not is_program(new):
        wrong.append(f"usr/bin/{NEW_NAME} is not an executable program file")
    if not is_program(other):
        wrong.append("usr/bin/boltty is not an executable program file")
    elif is_program(new) and filecmp.cmp(other, new, shallow=False):
        wrong.append(f"usr/bin/boltty is a copy of {NEW_NAME}")
    held = sorted(p.name for p in (root / "usr/bin").glob("*"))
    if held != sorted(["boltty", NEW_NAME, OLD_NAME]):
        wrong.append(f"usr/bin holds {held}")
    if not old.is_symlink():
        wrong.append(f"usr/bin/{OLD_NAME} is {'a file of its own' if old.exists() else 'missing'}, want a link")
    elif os.readlink(old) != NEW_NAME:
        wrong.append(f"usr/bin/{OLD_NAME} links to {os.readlink(old)!r}, want {NEW_NAME!r}")
    others = sorted(str(p.relative_to(root)) for p in root.rglob("*") if "gpui" in p.name and p != old)
    if others:
        wrong.append(f"other paths name gpui: {others[:3]}")
    desktop = root / "usr/share/applications/boltty.desktop"
    if not desktop.is_file():
        wrong.append("no app-menu entry")
    else:
        execs = [line for line in desktop.read_text(encoding="utf-8").splitlines() if line.startswith("Exec=")]
        if execs != [f"Exec={NEW_NAME}"]:
            wrong.append(f"the app-menu entry has {execs}, want Exec={NEW_NAME}")
        lines = desktop.read_text(encoding="utf-8").splitlines()
        for key, value in KEPT_ENTRY.items():
            found = [line for line in lines if line.startswith(f"{key}=")]
            if found != [f"{key}={value}"]:
                wrong.append(f"the app-menu entry has {found}, want {key}={value}")
        checked = subprocess.run(["desktop-file-validate", str(desktop)], capture_output=True, text=True, check=False)
        if checked.returncode:
            wrong.append(f"desktop-file-validate: {checked.stdout.strip()[:200]}")
    metainfo = root / "usr/share/metainfo/com.servorra.Boltty.metainfo.xml"
    if not metainfo.is_file():
        wrong.append("no AppStream metadata")
    else:
        component = ET.parse(metainfo).getroot()
        ident = component.findtext("id")
        if ident != KEPT_ID:
            wrong.append(f"the AppStream metadata has the id {ident!r}, want {KEPT_ID!r}")
        launchable = [e.text for e in component.findall("./launchable")]
        if launchable != [KEPT_LAUNCHABLE]:
            wrong.append(f"the AppStream metadata launches {launchable}, want {KEPT_LAUNCHABLE}")
        developers = [
            (e.get("id"), [(child.tag, (child.text or "").strip()) for child in e])
            for e in component.findall("./developer")
        ]
        if developers != [(DEVELOPER_ID, [("name", DEVELOPER_NAME)])]:
            wrong.append(
                f"the AppStream metadata's developers are {developers}, want one "
                f"<developer id={DEVELOPER_ID!r}> holding only <name>{DEVELOPER_NAME}</name>"
            )
        binaries = [b.text for b in component.findall("./provides/binary")]
        if NEW_NAME not in binaries:
            wrong.append(f"the AppStream metadata provides the binaries {binaries}, want {NEW_NAME}")
        checked = subprocess.run(
            ["appstreamcli", "validate", "--no-net", str(metainfo)], capture_output=True, text=True, check=False
        )
        if checked.returncode:
            wrong.append(f"appstreamcli validate: {checked.stdout.strip()[:200]}")
    naming = []
    for file in sorted(p for p in root.rglob("*") if p.is_file() and not p.is_symlink()):
        data = file.read_bytes()
        if b"\0" not in data and OLD.search(data.decode(errors="replace")):
            naming.append(str(file.relative_to(root)))
    if naming:
        wrong.append(f"staged text names the old command: {naming[:3]}")
    return wrong


# ---------------------------------------------------------------- running both names


def server_programs(sock):
    """The program files of the processes started as the session server of `sock`."""
    found = set()
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            words = (entry / "cmdline").read_bytes().split(b"\0")
            if b"--server" in words and os.fsencode(sock) in words:
                found.add(os.path.realpath(os.readlink(entry / "exe")))
        except OSError:
            continue
    return found


def wait(test, seconds):
    deadline = time.monotonic() + seconds
    while not (value := test()) and time.monotonic() < deadline:
        time.sleep(0.2)
    return value


def connects(sock):
    with socket.socket(socket.AF_UNIX) as stream:
        try:
            stream.connect(str(sock))
        except OSError:
            return False
        return True


def window_class(window):
    """xprop's line for the open window's WM_CLASS."""
    asked = ["xprop", "-id", window.wid]
    if FAULT == "window-class-renamed":
        run([*asked, "-f", "WM_CLASS", "8s", "-set", "WM_CLASS", NEW_NAME], env=window.env)
    return run([*asked, "WM_CLASS"], env=window.env).strip()


def run_name(chrome, root, name, work):
    """The wrong things seen running the staged `name`, and its --print-defaults output."""
    app = root / "usr/bin" / name
    program = os.path.realpath(root / "usr/bin" / NEW_NAME)
    wrong, defaults = [], None
    if not app.exists():
        return [f"no {app.relative_to(root)}"], None
    window = chrome.RealWindow(1, work, app, CONFIG)
    try:
        ran = window.work / "home/HIH/ran"
        time.sleep(2)
        window.type("echo ran > ran")
        window.key("Return")
        if not wait(ran.exists, 15):
            wrong.append("a command typed in the window did not run")
        shown = window_class(window)
        if shown != KEPT_CLASS:
            wrong.append(f"the window has {shown!r}, want {KEPT_CLASS!r}")
        servers = server_programs(window.work / "window.sock")
        if servers != {program}:
            wrong.append(f"the window's server runs {sorted(servers)}, want the staged {NEW_NAME}")
        sock = window.work / "runtime/own.sock"
        server = subprocess.Popen(
            [str(app), "--server", "--socket", str(sock), "--config", str(window.config_path)],
            env=window.env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        try:
            if not wait(lambda: connects(sock), 20):
                wrong.append(f"--server --socket takes no connection (exit {server.poll()})")
        finally:
            server.terminate()
            server.wait(timeout=10)
        printed = subprocess.run(
            [str(app), "--print-defaults"], env=window.env, capture_output=True, text=True, timeout=30, check=False
        )
        try:
            defaults = json.loads(printed.stdout)
        except json.JSONDecodeError:
            wrong.append(f"--print-defaults printed no JSON (exit {printed.returncode})")
    finally:
        window.close()
    return wrong, defaults


def r5(root, work):
    sys.path.insert(0, str(ROOT / "scripts/window-chrome"))
    import chrome_harness  # needs numpy and PIL, which only this check does

    wrong, printed = [], {}
    for name in (NEW_NAME, OLD_NAME):
        folder = work / f"run-{name}"
        folder.mkdir(mode=0o700)
        try:
            found, printed[name] = run_name(chrome_harness, root, name, folder)
        except Exception as error:  # noqa: BLE001 - a crash fails the name, never passes it
            found = [f"{type(error).__name__}: {error}"]
        wrong += [f"as {name}: {item}" for item in found]
    first, second = printed.get(NEW_NAME), printed.get(OLD_NAME)
    if first is not None and second is not None and (first != second or not isinstance(first, dict) or not first):
        wrong.append("--print-defaults differs between the two names or is no object")
    return wrong


# ---------------------------------------------------------------- run


def main():
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if FAULT and FAULT.startswith("arch-git-") and STAGE and not STAGE_GIT:
        print(f"FAIL: the fault {FAULT} needs --stage-git beside --stage")
        return 1
    if ONLY - set(NAMES):
        print(f"FAIL: unknown checks {sorted(ONLY - set(NAMES))}")
        return 1
    wanted = [number for number in NAMES if not ONLY or number in ONLY]
    results = {}

    def check(number, body):
        try:
            wrong = body()
        except (Broken, OSError, ET.ParseError) as error:
            wrong = [f"stopped: {error}"]
        results[number] = not wrong
        name = NAMES[number]
        print(f"FAIL {number} {name}: {'; '.join(wrong)}" if wrong else f"PASS {number} {name}", flush=True)

    for number, body in (("R1", r1), ("R2", r2), ("R3", r3)):
        if number in wanted:
            check(number, body)
    if {"R4", "R5"} & set(wanted):
        work = Path(tempfile.mkdtemp(prefix="boltty-rename-gate.", dir=TMP))
        try:
            roots, why = {}, None
            try:
                if STAGE:
                    roots = {"arch": Path(STAGE).resolve()}
                    if STAGE_GIT:
                        roots["arch-git"] = Path(STAGE_GIT).resolve()
                else:
                    build()
                    roots = {name: package(name, work) for name in PACKAGES}
                roots = {name: planted(name, root, work) for name, root in roots.items()}
            except (Broken, OSError) as error:
                why = f"no staged package: {error}"
            if "R4" in wanted:
                check("R4", lambda: [why] if why else [
                    f"{name}: {item}" for name, root in roots.items() for item in package_faults(root)
                ])
            if "R5" in wanted:
                check("R5", lambda: [why] if why else r5(roots["arch"], work))
        finally:
            if KEEP:
                print(f"work folder: {work}")
            else:
                shutil.rmtree(work, ignore_errors=True)
    passed = bool(results) and all(results.values())
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
