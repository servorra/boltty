#!/usr/bin/python3
"""Gate for Settings for everything (editor-plan.md 13.1 and 13.6 P): "Reset to default" on a changed row and
"Reset page to defaults" on every page, removing keys from the config file and keeping the user's own data; one table
of defaults; the editor's values taking effect live; the protecting choices having no key; ranges. Checks P1 to P7
and P3b, on a real window (side_window.SideWindow).

Usage: gate_settings_reset.py [--app PATH] [--fault NAME] [--only P1|...|P7|P3b] [--keep]

Record contract (screen "settings"), shared with scripts/ai-help/gate_ai_settings.py:
  - settings-row landmark per row: fields key (the config key; "language_servers.<lang>" for a language server's row),
    value (the value shown, as text: "on"/"off", the number, the choice's name, a server's command joined by spaces),
    changed (true when the value differs from Boltty's default: the row's dot) and default (the row's default as a
    JSON value, as config::DEFAULTS has it).
  - a changed row holds a button "Reset to default" in group row:<key>, with the field tooltip "Reset to default:
    <the default as shown>"; a row at its default holds neither the dot nor the button.
  - "Reset page to defaults": a button in group settings-page inside the title bar (settings-header), only while a row
    of the page is changed. It opens the popover screen reset-confirm: one landmark reset-confirm-line per changed row
    (index in page order; fields row, value and default, as shown) and the buttons "Reset page" and "Cancel".
  - Editor > Tab size is a stepper ("−"/"+", step 1) in group row:editor_tab_size; Soft wrap a segmented control (Off,
    On); Format on save a switch; Colours up to a field; Files that are not UTF-8 a segmented control
    ("Open read-only", "Don't open"); Restart a crashed server a field for the count.
  - `boltty-cli --print-defaults` prints config::DEFAULTS as one JSON object {key: default}.
  - The editor pane (Ctrl+Shift+O, a path, Enter): landmark editor-bar (field text: the bar's message), editor-notice
    (field text: a notice instead of a pane; a refused file's at index 1,000,000, so the lowest drawn index is read), editor-spans (field count: colour spans on the drawn lines) and
    editor-lsp (field state: the language server's state as the bar shows it).

Expected results, fixed before the run:
  P1 Reset shows   On every page, every row's Reset to default is there exactly when its changed is true, and the title
                   bar's Reset page to defaults exactly when some row of the page is changed. Editor starts with no row
                   changed and no Reset page. Tab size − − (2): that row alone is changed, its Reset's tooltip is exactly
                   "Reset to default: 4", and Reset page to defaults appears. Fault reset-always.
  P2 Reset         Then Reset to default on Tab size: config.json parsed has no editor_tab_size and every other key and
     restores      value as before; the row shows "4"; in an editor on an empty file, Tab, "x" and Ctrl+S save exactly
                   "    x\n" (4 spaces, and the newline editor_final_newline adds by default). The same with config.xml
                   (no <editor_tab_size>, every other element as before).
                   Fault reset-writes-old.
  P3 Reset page    Editor with Tab size 2, Soft wrap On and Format on save off, and language_servers holding kotlin
                   {"command": ["fake_lsp_server.py", "--scenario", "echo"], "root_markers": ["build.gradle.kts"]} and
                   nim {"command": ["nimlangserver"], "root_markers": ["nimble.json"]}: Reset page to defaults lists
                   exactly Soft wrap, Tab size, Format on save in the page's order (rows, with values On, 2, off and
                   defaults Off, 4, on);
                   Cancel leaves config.json as it was. Reset page then removes those three keys; language_servers
                   stays byte for byte (as JSON), and every key of the other pages is unchanged.
                   Faults reset-page-all, reset-page-user-data.
  P3b One server   Reset to default on the Kotlin row removes only language_servers.kotlin: the row then shows
                   "kotlin-lsp --stdio" and nim stays. Fault row-reset-whole-list.
  P4 One table     Every row's default (all pages, scrolled through) equals --print-defaults' value for its key (the
                   explicit table boltty_state::config::DEFAULTS; language_servers.<lang> against its
                   "language_servers" entry when the table has one); a row of the user's own data, which the table
                   has no key for, has a null default; every key of the table but language_servers has a row. The
                   prompts (OWN_TEXT) are the user's own text too: their rows have a null default, and their Reset is
                   gate_signin_window.py's 29w. profile and log (CARD) have their rows in main's card on Servers, which
                   show the table's values, unchanged; restore_programs is a list with a row to add one. At the
                   gate's base config (BASE), a row is changed exactly when BASE sets its key to a value other than
                   the table's. Fault default-twice (a row's shown value bent: changed at the base config).
  P5 Editor values A 1.5 MiB Rust file open with colours (editor-spans count above 0): Colours up to typed
     live          1 makes, within 1 s, editor-spans count 0 and editor-bar text exactly "Colours are off for files over
                   1 MiB". Files that are not UTF-8 "Don't open": opening latin1.txt gives editor-notice text exactly
                   "This file is not valid UTF-8 and is not opened.". Restart a crashed server 0, with the Kotlin
                   server the fake LSP server on `crash`: opening a .kt file gives editor-lsp state exactly "stopped after
                   1 crash" within 3 s, and the fake's log shows one start. Fault limit-not-live.
  P6 Fixed stays   No settings-row key and no --print-defaults key among the protecting choices (FIXED below). A config
     fixed         with "editor_project_servers": true: the window's stderr holds exactly "editor_project_servers is not a
                   setting: Boltty never takes server commands from a project folder". Fault project-servers-key.
  P7 Ranges        "editor_tab_size": 0: stderr holds "editor_tab_size must be between 1 and 16" and the Tab size row
                   shows 4. Fault range-unchecked.

Prints one "PASS Pn name" or "FAIL Pn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Window faults go
in BOLTTY_CONTROL_FAULT (--fault NAME).
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
sys.path.insert(0, str(REPO / "scripts/ai-help"))
import gate_ai_settings as ui
from chrome_harness import Fail, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
FAKE_LSP = REPO / "scripts/editor/fake_lsp_server.py"
BASE = {
    "restore_layout": False,
    "new_window_panes": 1,
    "history": False,
    "animations": False,
    "cursor_blink": "off",
}
KOTLIN = {"command": ["fake_lsp_server.py", "--scenario", "echo"], "root_markers": ["build.gradle.kts"]}
NIM = {"command": ["nimlangserver"], "root_markers": ["nimble.json"]}
FIXED = (
    "editor_project_servers",
    "editor_write_without_save",
    "editor_repo_git_programs",
    "lsp_install",
    "lsp_max_frame_mib",
    "lsp_max_diagnostics",
    "lsp_max_completions",
    "lsp_max_hover_kib",
    "lsp_max_json_depth",
    "editor_max_file_gib",
)
OWN_TEXT = ("ai_default_prompt", "ai_system_prompt", "ai_system_prompt_mode")
CARD = ("profile", "log")
PROJECT_SERVERS = "editor_project_servers is not a setting: Boltty never takes server commands from a project folder"
TAB_RANGE = "editor_tab_size must be between 1 and 16"

NAMES = {
    "P1": "reset-shows",
    "P2": "reset-restores",
    "P3": "reset-page",
    "P3b": "one-server-row",
    "P4": "one-table",
    "P5": "editor-values-live",
    "P6": "fixed-stays-fixed",
    "P7": "ranges",
}
FAULTS = {
    "reset-always": "P1",
    "reset-writes-old": "P2",
    "reset-page-all": "P3",
    "reset-page-user-data": "P3",
    "row-reset-whole-list": "P3b",
    "default-twice": "P4",
    "limit-not-live": "P5",
    "project-servers-key": "P6",
    "range-unchecked": "P7",
}
results = {}


def check(number, passed, why=""):
    results[number] = passed
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


class Window:
    """A SideWindow on a JSON config (`config`) or, with xml=True, the same keys in config.xml; closed on exit."""

    def __init__(self, config=None, xml=False, extra_env=None):
        self.config = {**BASE, **(config or {})}
        self.xml = xml
        self.extra_env = extra_env or {}
        self.work = self.win = None

    def write_xml(self, work):
        work.mkdir(parents=True, exist_ok=True)
        path = work / "config.xml"
        body = "".join(
            f"  <{k}>{('true' if v else 'false') if isinstance(v, bool) else v}</{k}>\n" for k, v in self.config.items()
        )
        path.write_text(f'<?xml version="1.0"?>\n<boltty version="1">\n{body}</boltty>\n', encoding="utf-8")
        return path

    def __enter__(self):
        self.work = Path(tempfile.mkdtemp(prefix="boltty-settings-reset-"))
        env = {"SHELL": "/bin/bash", "PATH": f"{FAKE_LSP.parent}:/usr/bin:/bin", **self.extra_env}
        # Python calls __exit__ only once __enter__ has returned, so a failure before that cleans up here.
        try:
            self.win = SideWindow(
                self.work,
                APP,
                self.config,
                fault=FAULT,
                extra_env=env,
                keep=KEEP,
                config_file=self.write_xml if self.xml else None,
            )
            until(lambda: self.win.screen("main-window"), "the window draws", 20)
            time.sleep(1.0)
        except BaseException:
            self.__exit__()
            raise
        return self.win

    def __exit__(self, *exc):
        try:
            if self.win is not None:
                self.win.close()
        finally:
            if not KEEP and self.work is not None:
                shutil.rmtree(self.work, ignore_errors=True)
        return False


def open_page(win, page):
    ui.open_ai_page(win, page)


def page_names(win):
    ui.open_settings(win)
    ui.kit.wait_for(lambda: ui.labels_of(ui.controls(win), "settings-pages"), 3)
    return ui.labels_of(ui.controls(win), "settings-pages")


def every_row(win):
    """{key: settings-row line} for the whole open page, scrolled from top to bottom, with each key's Reset seen."""
    seen, resets = {}, {}
    x, y = ui.panel_point(win)
    for _ in range(20):
        win.wheel(x, y, 2, down=False)
    for _ in range(40):
        for key, line in ui.rows(win).items():
            seen[key] = line
            if ui.find(win, f"row:{key}", "Reset to default"):
                resets[key] = ui.find(win, f"row:{key}", "Reset to default")
        win.wheel(x, y, 2, down=True)
        time.sleep(0.08)
    return seen, resets


def page_reset(win):
    return ui.find(win, "settings-page", "Reset page to defaults")


def json_config(win):
    return json.loads(Path(win.config_path).read_text(encoding="utf-8"))


def xml_config(win):
    root = ET.fromstring(Path(win.config_path).read_text(encoding="utf-8"))
    return {child.tag: ET.tostring(child) for child in root}


def stepper(win, key, label, times):
    for _ in range(times):
        ui.press(win, key, label)


def save_with_tab(win):
    """Opens an empty file in the editor, presses Tab, types x, saves; returns the file's bytes."""
    path = Path(win.work) / "home" / "HIH" / "indent.txt"
    path.write_text("", encoding="utf-8")
    win.key("Escape")
    win.key("ctrl+shift+o")
    time.sleep(0.5)
    win.type(str(path))
    win.key("Return")
    time.sleep(1.0)
    win.key("Tab")
    win.type("x")
    win.key("ctrl+s")
    time.sleep(1.0)
    return path.read_text(encoding="utf-8")


def defaults():
    run = subprocess.run([str(APP.with_name("boltty-cli")), "--print-defaults"], capture_output=True, text=True, timeout=20, check=False)
    if run.returncode != 0:
        raise Fail(f"boltty-cli --print-defaults exited {run.returncode}: {run.stderr.strip()[-200:]}")
    return json.loads(run.stdout)


# ---------------------------------------------------------------- the checks


def p1():
    wrong = []
    with Window() as win:
        for page in page_names(win):
            open_page(win, page)
            seen, resets = every_row(win)
            mismatch = sorted(k for k, line in seen.items() if bool(line.get("changed")) != (k in resets))
            if mismatch:
                wrong.append(f"{page}: Reset not where changed is true for {mismatch}")
            if bool(page_reset(win)) != any(line.get("changed") for line in seen.values()):
                wrong.append(f"{page}: Reset page to defaults shown {bool(page_reset(win))}")
        open_page(win, "Editor")
        seen, _ = every_row(win)
        if any(line.get("changed") for line in seen.values()) or page_reset(win):
            wrong.append("Editor starts with a changed row or Reset page")
        stepper(win, "editor_tab_size", "−", 2)
        seen, resets = every_row(win)
        changed = sorted(k for k, line in seen.items() if line.get("changed"))
        tooltip = (resets.get("editor_tab_size") or {}).get("tooltip")
        if changed != ["editor_tab_size"] or sorted(resets) != ["editor_tab_size"]:
            wrong.append(f"after Tab size 2: changed {changed}, Reset on {sorted(resets)}")
        if tooltip != "Reset to default: 4":
            wrong.append(f"Tab size's Reset tooltip {tooltip!r}")
        if not page_reset(win):
            wrong.append("no Reset page to defaults after Tab size 2")
    check("P1", not wrong, "; ".join(wrong))


def p2():
    wrong = []
    for xml in (False, True):
        form = "config.xml" if xml else "config.json"
        with Window(xml=xml) as win:
            read = xml_config if xml else json_config
            open_page(win, "Editor")
            before = read(win)
            stepper(win, "editor_tab_size", "−", 2)
            ui.press(win, "editor_tab_size", "Reset to default")
            time.sleep(0.5)
            after = read(win)
            if "editor_tab_size" in after or after != before:
                differ = sorted(k for k in set(before) | set(after) if before.get(k) != after.get(k))
                wrong.append(f"{form}: keys differ after the reset: {differ}")
            shown = ui.rows(win).get("editor_tab_size", {}).get("value")
            if shown != "4":
                wrong.append(f"{form}: the row shows {shown!r}")
            if not xml:
                saved = save_with_tab(win)
                # The default editor_final_newline (on, 13.1) ends the saved file with a newline.
                if saved != "    x\n":
                    wrong.append(f"the editor saved {saved!r} (want 4 spaces, x and a newline)")
    check("P2", not wrong, "; ".join(wrong))


def p3_window():
    return Window({"language_servers": {"kotlin": KOTLIN, "nim": NIM}})


def p3():
    wrong = []
    with p3_window() as win:
        open_page(win, "Editor")
        stepper(win, "editor_tab_size", "−", 2)
        ui.press(win, "editor_soft_wrap", "On")
        ui.press(win, "editor_format_on_save", None)
        before = json_config(win)
        button = ui.scroll_to(win, lambda: page_reset(win))
        win.click_box(button["box"])
        until(lambda: win.screen("reset-confirm"), "the reset-confirm popover", 3)
        lines = win.landmark_lines("reset-confirm-line")
        listed = [(lines[i].get("row"), lines[i].get("value"), lines[i].get("default")) for i in sorted(lines)]
        # In the page's order (editor-plan 13.1: Text, then Indentation, then Saving).
        want = [("Soft wrap", "On", "Off"), ("Tab size", "2", "4"), ("Format on save", "off", "on")]
        if listed != want:
            wrong.append(f"the confirmation lists {listed}")
        cancel = next((c for c in win.screen("reset-confirm").get("controls", []) if c.get("label") == "Cancel"), None)
        if cancel is None:
            raise Fail("no Cancel in reset-confirm")
        win.click_box(cancel["box"])
        time.sleep(0.5)
        if json_config(win) != before:
            wrong.append("Cancel changed config.json")
        win.click_box(ui.scroll_to(win, lambda: page_reset(win))["box"])
        reset = until(
            lambda: next(
                (c for c in (win.screen("reset-confirm") or {}).get("controls", []) if c.get("label") == "Reset page"),
                None,
            ),
            "Reset page in reset-confirm",
            3,
        )
        win.click_box(reset["box"])
        time.sleep(0.8)
        after = json_config(win)
        gone = ("editor_tab_size", "editor_soft_wrap", "editor_format_on_save")
        left = [k for k in gone if k in after]
        if left:
            wrong.append(f"still in config.json: {left}")
        if json.dumps(after.get("language_servers"), sort_keys=True) != json.dumps(
            before.get("language_servers"), sort_keys=True
        ):
            wrong.append(f"language_servers changed: {after.get('language_servers')}")
        others = sorted(k for k in before if k not in gone and before.get(k) != after.get(k))
        if others:
            wrong.append(f"other keys changed: {others}")
    check("P3", not wrong, "; ".join(wrong))


def p3b():
    with p3_window() as win:
        open_page(win, "Editor")
        ui.press(win, "language_servers.kotlin", "Reset to default")
        time.sleep(0.5)
        servers = json_config(win).get("language_servers", {})
        shown = ui.rows(win).get("language_servers.kotlin", {}).get("value")
        ok = "kotlin" not in servers and servers.get("nim") == NIM and shown == "kotlin-lsp --stdio"
        check("P3b", ok, f"language_servers now {servers}; the Kotlin row shows {shown!r}")


def p4():
    wrong = []
    table = defaults()
    with Window() as win:
        found = {}
        for page in page_names(win):
            open_page(win, page)
            if page == "Servers":
                controls = (win.screen("settings") or {}).get("controls", [])
                win.click_box(next(c["box"] for c in controls if c.get("label") == "Show the settings of main"))
                time.sleep(0.6)
            seen, _ = every_row(win)
            found.update(seen)
    for key in CARD:
        line = found.get(f"instance:main:{key}") or {}
        if str(line.get("value")).lower() != table[key] or line.get("changed"):
            wrong.append(f"main's card, {key}: value {line.get('value')!r}, changed {line.get('changed')!r}")
    for key, line in found.items():
        if key.startswith("language_servers.") and "language_servers" in table:
            want = (table.get("language_servers") or {}).get(key.split(".", 1)[1])
        elif key in table and key not in OWN_TEXT:
            want = table[key]
        else:
            # The user's own data (agent tools, AI models and choices, colour tokens, key bindings) has no entry in the
            # table, and its row carries a null default.
            want = None
        if line.get("default") != want:
            wrong.append(f"{key}: row default {line.get('default')!r}, table {want!r}")
        # At this config a row differs from Boltty's default only where the window's base config sets it to another
        # value. A row whose shown value is bent (default-twice) shows up as changed here.
        changed = key in table and key in BASE and BASE[key] != table[key]
        if bool(line.get("changed")) != changed:
            wrong.append(f"{key}: changed {line.get('changed')!r} at the base config (want {changed})")
    rows = {**dict.fromkeys(CARD, "instance:main:{}"), "restore_programs": "{}.add"}
    missing = sorted(k for k in table if k != "language_servers" and rows.get(k, "{}").format(k) not in found)
    if missing:
        wrong.append(f"no row for {missing}")
    check("P4", not wrong, "; ".join(wrong[:8]))


def p5():
    wrong = []
    with Window() as win:
        home = Path(win.work) / "home" / "HIH"
        big = home / "big.rs"
        line = "fn f() { let x = 1; }\n"
        big.write_text(line * (int(1.5 * 1024 * 1024) // len(line) + 1), encoding="utf-8")
        latin = home / "latin1.txt"
        latin.write_bytes(b"caf\xe9\n")
        win.key("ctrl+shift+o")
        time.sleep(0.5)
        win.type(str(big))
        win.key("Return")
        coloured = until(lambda: (ui.kit.mark(win, "editor-spans").get("count") or 0) > 0 or None, "colours", 5)
        open_page(win, "Editor")
        ui.type_field(win, "editor_syntax_limit_mib", "1")
        win.key("Escape")
        off = ui.kit.wait_for(lambda: ui.kit.mark(win, "editor-spans").get("count") == 0, 1.5)
        bar = ui.kit.mark(win, "editor-bar").get("text")
        if not (coloured and off and bar == "Colours are off for files over 1 MiB"):
            wrong.append(f"limit 1: spans off within 1 s {bool(off)}, bar {bar!r}")
        open_page(win, "Editor")
        ui.press(win, "editor_non_utf8", "Don't open")
        win.key("Escape")
        win.key("ctrl+shift+o")
        time.sleep(0.5)
        win.type(str(latin))
        win.key("Return")

        # A file that is not opened has no pane: its notice is written at index 1,000,000, past every pane's slot
        # (RECORD.md, the editor pane), so the lowest drawn editor-notice of any index is read.
        def refused():
            lines = win.landmark_lines("editor-notice")
            drawn = [lines[i] for i in sorted(lines) if ui.kit.present(lines[i])]
            return drawn[0].get("text") if drawn else None

        notice = ui.kit.wait_for(refused, 3)
        if notice != "This file is not valid UTF-8 and is not opened.":
            wrong.append(f"latin1.txt: notice {notice!r}")
    if not FAKE_LSP.exists():
        wrong.append(f"no fake language server at {FAKE_LSP} (editor-plan section 12)")
    else:
        log = Path(tempfile.mkdtemp(prefix="boltty-lsp-log-")) / "lsp.log"
        crash = {"command": [str(FAKE_LSP), "--scenario", "crash", "--log", str(log)], "root_markers": []}
        with Window({"lsp_restarts": 0, "language_servers": {"kotlin": crash}}) as win:
            kt = Path(win.work) / "home" / "HIH" / "a.kt"
            kt.write_text("fun main() {}\n", encoding="utf-8")
            win.key("ctrl+shift+o")
            time.sleep(0.5)
            win.type(str(kt))
            win.key("Return")
            state = ui.kit.wait_for(
                lambda: ui.kit.mark(win, "editor-lsp").get("state") == "stopped after 1 crash" and True, 3
            )
            starts = log.read_text().count('"argv"') if log.exists() else 0
            if not state or starts != 1:
                wrong.append(f"lsp_restarts 0: state {ui.kit.mark(win, 'editor-lsp').get('state')!r}, starts {starts}")
        shutil.rmtree(log.parent, ignore_errors=True)
    check("P5", not wrong, "; ".join(wrong))


def p6():
    wrong = []
    table = defaults()
    with Window() as win:
        found = {}
        for page in page_names(win):
            open_page(win, page)
            seen, _ = every_row(win)
            found.update(seen)
    rows_fixed = [k for k in FIXED if k in found]
    table_fixed = [k for k in FIXED if k in table]
    if rows_fixed or table_fixed:
        wrong.append(f"protecting choices with a row {rows_fixed} or a default {table_fixed}")
    with Window({"editor_project_servers": True}) as win:
        time.sleep(1)
        if PROJECT_SERVERS not in win.errors():
            wrong.append(f"stderr lacks the project servers error: {win.errors().strip()[-200:]!r}")
    check("P6", not wrong, "; ".join(wrong))


def p7():
    with Window({"editor_tab_size": 0}) as win:
        time.sleep(1)
        said = TAB_RANGE in win.errors()
        open_page(win, "Editor")
        shown = ui.scroll_to(win, lambda: ui.rows(win).get("editor_tab_size")).get("value")
        check("P7", said and shown == "4", f"stderr holds the range error {said}; the row shows {shown!r}")


CHECKS = {"P1": p1, "P2": p2, "P3": p3, "P3b": p3b, "P4": p4, "P5": p5, "P6": p6, "P7": p7}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [ONLY] if ONLY else list(CHECKS)
    for number in chosen:
        try:
            CHECKS[number]()
        except (
            Fail,
            KeyError,
            IndexError,
            TypeError,
            ValueError,
            OSError,
            ET.ParseError,
            subprocess.CalledProcessError,
        ) as error:
            if number not in results:
                check(number, False, str(error))
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
