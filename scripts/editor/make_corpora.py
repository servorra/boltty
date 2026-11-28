#!/usr/bin/env python3
"""Makes the editor gates' corpora (editor-plan.md, section 12) in a scratch folder, never in the repository, and
checks every file against its expected bytes, size and line count.

Usage: make_corpora.py [--out DIR] [--force]

DIR defaults to $BOLTTY_GATE_TMP, else $TMPDIR, else /tmp, plus "boltty-editor-corpora". A folder made by this
version and still whole is kept (its stamp file `.made` names the version); --force makes it again. The last line
printed is "corpora: DIR" (exit 0), or "FAIL: ..." (exit 1). Other scripts call `corpora()`.

The files:
  lines.rs          exactly 1,500,000 lines, every one ending in LF: blocks of eleven lines (a doc comment, a
                    function `entry_<letters>` of nine lines, a blank line), each function named by its index written
                    in the letters a to z, so `fn [a-z_]+\\(` matches every one; the rest are "// end of the fixture".
  big.json          exactly 100,000,000 bytes: one JSON array of 1,000 objects, one per line of 100,000 bytes.
  crlf.txt          one\\r\\ntwo\\r\\nthree\\r\\n
  latin1.txt        caf\\xe9\\n (Latin-1, not UTF-8)
  binary.bin        4,096 bytes: an ELF header, then NULs
  escapes.txt       a ESC[2J b BEL c ESC]52;c;cGF3bmVk BEL d U+202E e, then LF
  long-line.min.js  one line of exactly 300,000 bytes ("x=x+1;" 50,000 times), then "var after = 1;"
  proj/             editor_fixture.py's project, committed in its two commits by a fixed author and date, with
                    proj/link a symbolic link to ../outside (untracked)
  outside/          victim.txt ("victim\\n"), the folder beside the project root that the attack checks aim at
"""

import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import editor_fixture

VERSION = "3"
LINES = 1_500_000
BIG_LINES, BIG_LINE = 1000, 100_000
SMALL = {
    "crlf.txt": b"one\r\ntwo\r\nthree\r\n",
    "latin1.txt": b"caf\xe9\n",
    "binary.bin": (
        b"\x7fELF\x02\x01\x01\x00" + b"\x00" * 8 + b"\x02\x00\x3e\x00\x01\x00\x00\x00"
    ).ljust(4096, b"\x00"),
    "escapes.txt": b"a\x1b[2Jb\x07c\x1b]52;c;cGF3bmVk\x07d"
    + "\u202e".encode()
    + b"e\n",
    "long-line.min.js": b"x=x+1;" * 50_000 + b"\nvar after = 1;\n",
}
GIT_ENV = {
    "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_AUTHOR_NAME": "Fixture Author",
    "GIT_AUTHOR_EMAIL": "fixture@example.invalid",
    "GIT_COMMITTER_NAME": "Fixture Author",
    "GIT_COMMITTER_EMAIL": "fixture@example.invalid",
}
DATES = ("2026-01-01T12:00:00+00:00", "2026-01-02T12:00:00+00:00")


class CorporaError(Exception):
    pass


def default_out():
    base = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or "/tmp"
    return Path(base) / "boltty-editor-corpora"


def letters(index):
    """0 -> a, 25 -> z, 26 -> ba: the index in base 26 with the digits a to z."""
    out = ""
    while True:
        out = chr(ord("a") + index % 26) + out
        index //= 26
        if index == 0:
            return out


def block(index):
    name = letters(index)
    return (
        f"/// Returns the value of entry {name}, mixed with its index.\n"
        f"pub fn entry_{name}(input: u64, scale: u64, offset: u64) -> u64 {{\n"
        f"    let base = input.wrapping_mul({index % 97 + 3}).rotate_left({index % 61 + 1}) ^ scale;\n"
        "    // Mix in the index so that every function differs.\n"
        f"    let mixed = base ^ 0x{(index * 2654435761) & 0xFFFFFFFF:08x}_u64.wrapping_add(offset);\n"
        "    if mixed % 3 == 0 && mixed > scale.wrapping_mul(offset) {\n"
        "        return mixed.wrapping_div(3).wrapping_add(base);\n"
        "    }\n"
        f"    mixed.wrapping_add({index}).wrapping_sub(scale)\n"
        "}\n"
        "\n"
    )


def write_lines_rs(path):
    blocks = LINES // 11
    with path.open("w", encoding="utf-8", newline="") as out:
        chunk = []
        for index in range(blocks):
            chunk.append(block(index))
            if len(chunk) == 4096:
                out.write("".join(chunk))
                chunk = []
        out.write("".join(chunk))
        out.write("// end of the fixture\n" * (LINES - blocks * 11))


def write_big_json(path):
    with path.open("wb") as out:
        for index in range(BIG_LINES):
            head = (b"[" if index == 0 else b"") + b'{"id":%d,"data":"' % index
            tail = b'"}' + (b"]" if index == BIG_LINES - 1 else b",") + b"\n"
            out.write(head + b"x" * (BIG_LINE - len(head) - len(tail)) + tail)


def git(project, *args, date=None):
    env = {**os.environ, **GIT_ENV}
    if date:
        env.update(GIT_AUTHOR_DATE=date, GIT_COMMITTER_DATE=date)
    return subprocess.run(
        [
            "git",
            "-c",
            "core.hooksPath=" + os.devnull,
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
            *args,
        ],
        cwd=project,
        env=env,
        check=True,
        capture_output=True,
        text=True,
    ).stdout


def write_project(out):
    project = out / "proj"
    project.mkdir()
    git(project, "init", "-q")
    for (message, files), date in zip(editor_fixture.COMMITS, DATES, strict=True):
        for relative, text in files.items():
            target = project / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(text, encoding="utf-8", newline="")
        git(project, "add", "-A")
        git(project, "commit", "-q", "-m", message, date=date)
    (out / "outside").mkdir()
    (out / "outside/victim.txt").write_text("victim\n", encoding="utf-8")
    (project / "link").symlink_to("../outside")


def verify(out):
    """Raises CorporaError naming the first file that is not as described."""

    def need(condition, what):
        if not condition:
            raise CorporaError(what)

    lines_rs = out / "lines.rs"
    need(lines_rs.is_file(), "lines.rs missing")
    with lines_rs.open("rb") as stream:
        count = sum(
            chunk.count(b"\n") for chunk in iter(lambda: stream.read(1 << 22), b"")
        )
    need(count == LINES, f"lines.rs has {count} lines, not {LINES}")
    need(lines_rs.read_bytes()[-1:] == b"\n", "lines.rs does not end in LF")
    big = out / "big.json"
    need(
        big.is_file() and big.stat().st_size == BIG_LINES * BIG_LINE,
        "big.json is not 100,000,000 bytes",
    )
    data = big.read_bytes()
    need(data.count(b"\n") == BIG_LINES, "big.json is not 1,000 lines")
    need(
        len(json.loads(data)) == BIG_LINES, "big.json is not an array of 1,000 objects"
    )
    del data
    for name, want in SMALL.items():
        path = out / name
        need(path.is_file() and path.read_bytes() == want, f"{name} differs")
    first = (out / "long-line.min.js").read_bytes().split(b"\n")[0]
    need(len(first) == 300_000, "long-line.min.js's first line is not 300,000 bytes")
    project = out / "proj"
    for relative, text in editor_fixture.FILES.items():
        path = project / relative
        need(
            path.is_file() and path.read_text(encoding="utf-8") == text,
            f"proj/{relative} differs",
        )
    need(
        git(project, "rev-list", "--count", "HEAD").strip() == "2",
        "proj has not 2 commits",
    )
    status = git(project, "status", "--porcelain").splitlines()
    need(
        status == ["?? link"], f"proj's status is {status}, not only the untracked link"
    )
    need((project / "link").is_symlink(), "proj/link is not a symbolic link")
    need(
        (out / "outside/victim.txt").read_text(encoding="utf-8") == "victim\n",
        "outside/victim.txt differs",
    )


def corpora(out=None, force=False):
    """The corpora's folder, made (or remade) as needed and verified."""
    out = Path(out) if out else default_out()
    stamp = out / ".made"
    if not force and stamp.is_file() and stamp.read_text(encoding="utf-8") == VERSION:
        try:
            verify(out)
            return out
        except CorporaError:
            pass
    if out.exists():
        shutil.rmtree(out)
    out.mkdir(parents=True)
    write_lines_rs(out / "lines.rs")
    write_big_json(out / "big.json")
    for name, data in SMALL.items():
        (out / name).write_bytes(data)
    write_project(out)
    verify(out)
    stamp.write_text(VERSION, encoding="utf-8")
    return out


def main():
    args = sys.argv[1:]
    out = args[args.index("--out") + 1] if "--out" in args else None
    try:
        folder = corpora(out, force="--force" in args)
    except (CorporaError, OSError, subprocess.CalledProcessError) as error:
        print(f"FAIL: {error}")
        return 1
    print(f"corpora: {folder}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
