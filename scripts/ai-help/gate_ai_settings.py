#!/usr/bin/python3
"""Gate for step S, Settings > AI help: the page's layout, its rows' round trip to config.xml, the key field into the
keyring, Test connection, Post-AI, Reset to default and Reset page to defaults, and settings reaching the requests.
Checks S1 to S8 of ai-help-plan.md section 9, on a real window (gate_ai_help.AiWindow) against the fake model server,
with a private keyring (never the user's).

Usage: gate_ai_settings.py [--app PATH] [--fault NAME] [--only S1|...|S8] [--keep]

Record contract, beside the Settings contract of scripts/settings/gate_settings_layout.py (screen "settings"):
  - the section list (list-row controls, group settings-pages) holds "AI help" between "Agents" and "History";
    settings-title's text is "AI help" on the page; the screen line's "page" is "AI help".
  - every row's settings-row landmark carries `key` (its config key) and `value` (the value it shows, as text: "on" or
    "off" for a switch, the number for a stepper or field, the model's name or "Same as default" for a model choice).
  - the controls of a row are in group row:<key>: ai_default, ai_ask_model and ai_panel_model are openers (kind
    button, 32 high) of a popover screen "model-menu" whose menu-item labels are the choices; ai_send_shell_folder is
    a switch; ai_context_lines is a stepper (buttons "−" and "+", a step of 10, stopping at 0 and 2000); the other ten
    numbers are fields (kind field, 32 high: Enter stores what was typed when it is inside the range, else the field
    keeps the stored value). A changed row also holds a button "Reset to default".
  - the page's "Reset page to defaults" is a button in group settings-page, in the title bar, shown while any row is
    changed; it opens a popover screen "reset-confirm" listing one landmark reset-confirm-line per changed row (index in
    page order; fields row, value and default, as shown) with the buttons "Reset page" and "Cancel" (editor-plan.md
    13.1). A changed row's settings-row line has `changed` true (its dot), and its Reset to default carries the field
    `tooltip` "Reset to default: <the default as shown>".
  - each model in the list is a landmark ai-model-row (index in list order, field `model`: the model's name; a field
    `name` would overwrite the landmark's own name on its record line), with an "Edit" button in
    group ai-model:<name>; "Add model" is a button in group ai-models.
  - the model editor, opened in place by Edit: its fields are controls kind field in group ai-model-editor, each 280
    wide (Name, Endpoint, and the others the mockup shows); the key's state is the landmark ai-key-state (text "in
    keyring", or "None" with no key); "Change" (group ai-model-editor) shows a masked field labelled "Key", where
    Enter writes the key with gpui-ce's credential API and clears the field; "Test connection" (group
    ai-model-editor) writes the landmark ai-test-result (text) and, on success, the landmark ai-model-ids (field
    `ids`: the model ids /models listed, in order).

Expected results, fixed before the run (P the fake's port; KEY gate_ai_help.FIXTURE_KEY):
  S1 layout     AI help sits between Agents and History in the section list; on the page every settings-row (as the
                page is scrolled through) is at least 64 high; the model openers and the fields are 32 high (+-1); in
                local-fast's editor every field is 280 wide (+-1). Fault ai-field-120.
  S2 round trip Default model -> cloud-large, Ask in the input -> cloud-large, Help panel -> local-fast; Shell and
                folder off; Recent output + + (70); and each field typed a value inside its range: Attached block 600,
                Earlier messages 30, Earlier messages size 128, Connect 10, First word 90, Between words 45, Whole
                answer 600, Longest answer 128, Most tokens asked for 2048. config.xml then holds exactly those values
                (ai_default, ai_ask_model, ai_panel_model, and each key). Bounds: Recent output at 2000 (written in the
                file) and + stays 2000; Connect typed 61 leaves the file's value (10). Fault ai-setting-not-written.
  S3 key field  cloud-large's editor: Change, type KEY, Enter: within 3 s ai-key-state reads "in keyring"; the private
                keyring holds KEY under url "boltty-ai:cloud-large@<its url>", username cloud-large; neither
                config.xml nor the control record holds 8 consecutive characters of KEY. Fault key-field-records-text.
  S4 Test       local-fast on `propose`: ai-test-result's text matches "Answered in N ms" and ai-model-ids' ids are
     connection [qwen3-coder-30b-a3b, gpt-oss-20b, gemma-3-12b-it]. With nothing listening: the text is exactly
                "local-fast did not answer. Nothing is listening at http://127.0.0.1:P/v1. Start the server in LM
                Studio (Developer, then Start Server), or choose another model." Fault test-connection-no-list.
  S5 Post-AI    post_ai on: the section list has no AI help; from Agents, Ctrl+Page_Down opens History; Tab through the
                section list never shows the AI help page. Fault postai-ai-page.
  S6 Reset to   A fresh config: no row of the eleven holds "Reset to default". Recent output + x7 (120): that row
     default    holds it, no other does, config.xml has <ai_context_lines>120</ai_context_lines>. Its Reset to default:
                the row's value is "50", it holds no Reset, and config.xml has no ai_context_lines element.
                Faults reset-keeps-value, reset-shown-at-default.
  S7 Reset page Recent output 120, First word 120 and Shell and folder off, then Reset page to defaults and its
                "Reset page" (its 3 reset-confirm-line landmarks name exactly those rows): the rows show 50, 60 and on, no row holds Reset, config.xml has none of the three
                keys, and its ai_models, ai_default, ai_ask_model and ai_panel_model elements and the keyring item are
                byte for byte as before. Fault page-reset-clears-models.
  S8 settings   Between words typed 5: an ask (owner ai_ask, model local-fast) on `stall` fails with exactly "The
     reach the  model stopped answering (5 s without a word)", the fake's disconnect 5 to 7 s after its first byte.
     requests   Most tokens asked for typed 1000: an `echo` request's body has "max_tokens": 1000. Attached block
                typed 10: a block printing block-01 ... block-40, attached, sends block-31 to block-40 and no lower
                one. Fault timeout-ignores-config.

Prints one "PASS Sn name" or "FAIL Sn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Window faults go
in BOLTTY_CONTROL_FAULT (--fault NAME).
"""

import json
import os
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
import gate_ai_help as kit

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
SCREEN = "settings"
KEY = kit.FIXTURE_KEY
ELEVEN = (
    "ai_send_shell_folder",
    "ai_context_lines",
    "ai_block_lines",
    "ai_history_turns",
    "ai_history_kib",
    "ai_connect_timeout_s",
    "ai_first_word_timeout_s",
    "ai_idle_timeout_s",
    "ai_answer_timeout_s",
    "ai_answer_kib",
    "ai_max_tokens",
)
FIELDS = {
    "ai_block_lines": "600",
    "ai_history_turns": "30",
    "ai_history_kib": "128",
    "ai_connect_timeout_s": "10",
    "ai_first_word_timeout_s": "90",
    "ai_idle_timeout_s": "45",
    "ai_answer_timeout_s": "600",
    "ai_answer_kib": "128",
    "ai_max_tokens": "2048",
}

NAMES = {
    "S1": "layout",
    "S2": "round-trip",
    "S3": "key-field",
    "S4": "test-connection",
    "S5": "post-ai",
    "S6": "reset-to-default",
    "S7": "reset-page",
    "S8": "settings-reach-requests",
}
FAULTS = {
    "ai-field-120": "S1",
    "ai-setting-not-written": "S2",
    "key-field-records-text": "S3",
    "test-connection-no-list": "S4",
    "postai-ai-page": "S5",
    "reset-keeps-value": "S6",
    "reset-shown-at-default": "S6",
    "page-reset-clears-models": "S7",
    "timeout-ignores-config": "S8",
}
results = {}
Fail = kit.Fail


def check(number, passed, why=""):
    results[number] = passed
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


# ---------------------------------------------------------------- Settings on the record


def controls(win):
    line = win.screen(SCREEN)
    return line.get("controls", []) if line else []


def labels_of(found, group):
    return [c.get("label") for c in found if c.get("group") == group]


def find(win, group, label=None, kind=None):
    """The first control of `group` (with that label and kind, when given) that is in view. The record lists every
    Settings control at its laid-out place; one scrolled out of the body carries "visible": false and cannot be
    clicked, so it does not count until the page is scrolled to it."""
    for c in controls(win):
        if (
            c.get("visible", True)
            and c.get("group") == group
            and (label is None or c.get("label") == label)
            and (kind is None or c["kind"] == kind)
        ):
            return c
    return None


def rows(win):
    """{key: settings-row line} for the rows now drawn."""
    return {
        line.get("key"): line
        for line in win.landmark_lines("settings-row").values()
        if line.get("key") and any(line.get("box") or [0, 0, 0, 0])
    }


def panel_point(win):
    box = win.landmark_box("settings-panel") or [0, 0, 800, 600]
    return box[0] + box[2] * 2 // 3, box[1] + box[3] // 2


def scroll_to(win, test, turns=40):
    """Turns the wheel over the page until `test()` gives something (a person scrolls the same way): first up to the
    top, then down."""
    found = test()
    if found:
        return found
    x, y = panel_point(win)
    for down in (False, True):
        for _ in range(turns):
            win.wheel(x, y, 2, down=down)
            time.sleep(0.1)
            found = test()
            if found:
                return found
    raise Fail("not found on the page after scrolling it through")


def control_of(win, key, label=None, kind=None):
    return scroll_to(win, lambda: find(win, f"row:{key}", label, kind))


def settings_open(win):
    """Whether Settings is open: its screen line has controls. The window writes the screen from the first frame, with
    no controls while Settings is closed, so the line alone says nothing."""
    return bool(controls(win))


def open_settings(win):
    if not settings_open(win):
        win.key("ctrl+comma")
        if not kit.wait_for(lambda: settings_open(win), 3):
            raise Fail("Settings did not open within 3 s of Ctrl+,")


def open_ai_page(win, page="AI help"):
    open_settings(win)
    # The section list is drawn a moment after the panel: wait for its item rather than read an empty list.
    item = kit.wait_for(lambda: find(win, "settings-pages", page), 3)
    if item is None:
        raise Fail(f"no {page!r} in the section list (it holds {labels_of(controls(win), 'settings-pages')})")
    win.click_box(item["box"])
    if not kit.wait_for(lambda: (win.screen(SCREEN) or {}).get("page") == page, 3):
        raise Fail(f"the {page} page did not open")


def press(win, key, label):
    c = control_of(win, key, label)
    win.click_box(c["box"])
    time.sleep(0.2)


def type_field(win, key, text):
    c = control_of(win, key, kind="field")
    win.click_box(c["box"])
    win.key("ctrl+a")
    win.type(text)
    win.key("Return")
    time.sleep(0.4)


def choose_model(win, key, name):
    c = control_of(win, key)
    win.click_box(c["box"])
    item = kit.wait_for(
        lambda: next((m for m in (win.screen("model-menu") or {}).get("controls", []) if m.get("label") == name), None),
        3,
    )
    if item is None:
        raise Fail(f"{key}'s menu has no {name!r}")
    win.click_box(item["box"])
    time.sleep(0.4)


def config_values(win):
    """{element: text} of config.xml's top-level elements, and the raw text of the four model elements."""
    text = Path(win.config_path).read_text(encoding="utf-8")
    root = ET.fromstring(text)
    values = {child.tag: (child.text or "").strip() for child in root}
    raw = {
        tag: ET.tostring(root.find(tag)) if root.find(tag) is not None else None
        for tag in ("ai_models", "ai_default", "ai_ask_model", "ai_panel_model")
    }
    return values, raw


def window(**options):
    return kit.AiWindow(APP, fault=FAULT, keep=KEEP, **options)


# ---------------------------------------------------------------- the checks


def s1():
    wrong = []
    with window() as win:
        open_ai_page(win)
        pages = labels_of(controls(win), "settings-pages")
        if (
            "AI help" not in pages
            or pages.index("AI help") != pages.index("Agents") + 1
            or pages[pages.index("AI help") + 1] != "History"
        ):
            wrong.append(f"section list {pages}")
        seen = {}
        x, y = panel_point(win)
        for _ in range(30):
            for key, line in rows(win).items():
                seen[key] = line["box"][3]
            win.wheel(x, y, 2, down=True)
            time.sleep(0.1)
        short = {k: h for k, h in seen.items() if h < 64}
        if not seen or short:
            wrong.append(f"rows under 64 high: {short} (of {len(seen)} rows)")
        for key in ("ai_default", "ai_ask_model", "ai_panel_model", "ai_block_lines"):
            c = control_of(win, key, kind=None if key.endswith("model") or key == "ai_default" else "field")
            if abs(c["box"][3] - 32) > 1:
                wrong.append(f"{key}'s control is {c['box'][3]} high")
        edit = scroll_to(win, lambda: find(win, f"ai-model:{kit.LOCAL}", "Edit"))
        win.click_box(edit["box"])
        fields = (
            kit.wait_for(
                lambda: [c for c in controls(win) if c.get("group") == "ai-model-editor" and c["kind"] == "field"], 3
            )
            or []
        )
        narrow = [(c.get("label"), c["box"][2]) for c in fields if abs(c["box"][2] - 280) > 1]
        if not fields or narrow:
            wrong.append(f"editor fields not 280 wide: {narrow} (of {len(fields)})")
    check("S1", not wrong, "; ".join(wrong))


def s2():
    wrong = []
    with window() as win:
        open_ai_page(win)
        choose_model(win, "ai_default", kit.CLOUD)
        choose_model(win, "ai_ask_model", kit.CLOUD)
        choose_model(win, "ai_panel_model", kit.LOCAL)
        press(win, "ai_send_shell_folder", None)
        press(win, "ai_context_lines", "+")
        press(win, "ai_context_lines", "+")
        for key, value in FIELDS.items():
            type_field(win, key, value)
        values, _ = config_values(win)
        want = {
            "ai_default": kit.CLOUD,
            "ai_ask_model": kit.CLOUD,
            "ai_panel_model": kit.LOCAL,
            "ai_send_shell_folder": "false",
            "ai_context_lines": "70",
            **FIELDS,
        }
        differ = {k: (values.get(k), v) for k, v in want.items() if values.get(k) != v}
        if differ:
            wrong.append(f"config.xml differs (got, want): {differ}")
        text = Path(win.config_path).read_text(encoding="utf-8")
        Path(win.config_path).write_text(
            re.sub(r"<ai_context_lines>\d+</ai_context_lines>", "<ai_context_lines>2000</ai_context_lines>", text),
            encoding="utf-8",
        )
        kit.wait_for(lambda: rows(win).get("ai_context_lines", {}).get("value") == "2000", 3)
        press(win, "ai_context_lines", "+")
        type_field(win, "ai_connect_timeout_s", "61")
        values, _ = config_values(win)
        if values.get("ai_context_lines") != "2000" or values.get("ai_connect_timeout_s") != "10":
            wrong.append(
                f"past the bounds: ai_context_lines {values.get('ai_context_lines')} (want 2000), "
                f"ai_connect_timeout_s {values.get('ai_connect_timeout_s')} (want 10)"
            )
    check("S2", not wrong, "; ".join(wrong))


def leaks(text, secret=KEY, window_=8):
    return any(secret[i : i + window_] in text for i in range(len(secret) - window_ + 1))


def s3():
    with kit.PrivateKeyring() as keyring, window(keyring=keyring) as win:
        open_ai_page(win)
        edit = scroll_to(win, lambda: find(win, f"ai-model:{kit.CLOUD}", "Edit"))
        win.click_box(edit["box"])
        change = kit.wait_for(lambda: find(win, "ai-model-editor", "Change"), 3)
        if change is None:
            raise Fail("no Change button in cloud-large's editor")
        win.click_box(change["box"])
        field = kit.wait_for(lambda: find(win, "ai-model-editor", "Key", "field"), 3)
        if field is None:
            raise Fail("no Key field after Change")
        win.click_box(field["box"])
        win.type(KEY)
        win.key("Return")
        state = kit.wait_for(lambda: (win.landmark_lines("ai-key-state").get(0) or {}).get("text") == "in keyring", 3)
        stored = keyring.lookup(url=f"boltty-ai:{kit.CLOUD}@{win.model_url}", username=kit.CLOUD)
        record = Path(win.record_path).read_text(encoding="utf-8", errors="replace")
        config = Path(win.config_path).read_text(encoding="utf-8")
        ok = bool(state) and stored == KEY and not leaks(record) and not leaks(config)
        check(
            "S3",
            ok,
            f"key state {(win.landmark_lines('ai-key-state').get(0) or {}).get('text')!r}; keyring holds the key "
            f"{stored == KEY}; key in the control record {leaks(record)}, in config.xml {leaks(config)}",
        )


def test_result(win, name):
    open_ai_page(win)
    edit = scroll_to(win, lambda: find(win, f"ai-model:{name}", "Edit"))
    win.click_box(edit["box"])
    button = kit.wait_for(lambda: find(win, "ai-model-editor", "Test connection"), 3)
    if button is None:
        raise Fail("no Test connection button in the editor")
    win.click_box(button["box"])
    result = kit.wait_for(lambda: (win.landmark_lines("ai-test-result").get(0) or {}).get("text"), 10)
    ids = (win.landmark_lines("ai-model-ids").get(0) or {}).get("ids")
    return result, ids


def s4():
    with window(scenario="propose") as win:
        result, ids = test_result(win, kit.LOCAL)
    with window(down=True) as win:
        down, _ = test_result(win, kit.LOCAL)
        want = (
            f"local-fast did not answer. Nothing is listening at {win.model_url}. Start the server in LM Studio "
            "(Developer, then Start Server), or choose another model."
        )
    ok = bool(re.fullmatch(r"Answered in \d+ ms", result or "")) and ids == kit.FAKE_MODEL_IDS and down == want
    check("S4", ok, f"test {result!r}, ids {ids}; down {down!r}")


def s5():
    with window(post_ai=True) as win:
        open_settings(win)
        kit.wait_for(lambda: labels_of(controls(win), "settings-pages"), 3)
        pages = labels_of(controls(win), "settings-pages")
        open_ai_page(win, "Agents")
        win.key("ctrl+Next")
        after = kit.wait_for(
            lambda: (win.screen(SCREEN) or {}).get("page") != "Agents" and (win.screen(SCREEN) or {}).get("page"), 3
        )
        seen = set()
        for _ in range(12):
            win.key("Tab")
            time.sleep(0.15)
            seen.add((win.screen(SCREEN) or {}).get("page"))
        ok = "AI help" not in pages and after == "History" and "AI help" not in seen
        check(
            "S5", ok, f"section list {pages}; Ctrl+Page_Down from Agents opened {after!r}; pages seen with Tab {seen}"
        )


def reset_buttons(win):
    return sorted(
        c["group"][4:]
        for c in controls(win)
        if c.get("label") == "Reset to default" and str(c.get("group", "")).startswith("row:ai_")
    )


def all_reset_buttons(win):
    """Every row:ai_* group holding Reset to default, over the whole page (scrolled through)."""
    found = set(reset_buttons(win))
    x, y = panel_point(win)
    for down in (False, True):
        for _ in range(20):
            win.wheel(x, y, 2, down=down)
            time.sleep(0.08)
            found |= set(reset_buttons(win))
    return sorted(found)


def s6():
    wrong = []
    with window() as win:
        open_ai_page(win)
        fresh = all_reset_buttons(win)
        if fresh:
            wrong.append(f"a fresh config shows Reset on {fresh}")
        for _ in range(7):
            press(win, "ai_context_lines", "+")
        changed = all_reset_buttons(win)
        values, _ = config_values(win)
        if changed != ["ai_context_lines"] or values.get("ai_context_lines") != "120":
            wrong.append(f"after 120: Reset on {changed}, config {values.get('ai_context_lines')!r}")
        press(win, "ai_context_lines", "Reset to default")
        time.sleep(0.5)
        shown = rows(win).get("ai_context_lines", {}).get("value")
        values, _ = config_values(win)
        if shown != "50" or "ai_context_lines" in values or find(win, "row:ai_context_lines", "Reset to default"):
            wrong.append(
                f"after Reset: row shows {shown!r}, config has ai_context_lines "
                f"{values.get('ai_context_lines')!r}, Reset still there "
                f"{bool(find(win, 'row:ai_context_lines', 'Reset to default'))}"
            )
    check("S6", not wrong, "; ".join(wrong))


def s7():
    wrong = []
    with kit.PrivateKeyring() as keyring, window(keyring=keyring) as win:
        keyring.store(KEY, url=f"boltty-ai:{kit.CLOUD}@{win.model_url}", username=kit.CLOUD)
        open_ai_page(win)
        _, before = config_values(win)
        for _ in range(7):
            press(win, "ai_context_lines", "+")
        type_field(win, "ai_first_word_timeout_s", "120")
        press(win, "ai_send_shell_folder", None)
        reset = scroll_to(win, lambda: find(win, "settings-page", "Reset page to defaults"))
        win.click_box(reset["box"])
        confirm = kit.wait_for(
            lambda: next(
                (c for c in (win.screen("reset-confirm") or {}).get("controls", []) if c.get("label") == "Reset page"),
                None,
            ),
            3,
        )
        if confirm is None:
            raise Fail("Reset page to defaults opened no reset-confirm with a Reset button")
        label = confirm.get("label")
        lines = win.landmark_lines("reset-confirm-line")
        listed = [lines[i].get("row") for i in sorted(lines) if kit.present(lines[i])]
        win.click_box(confirm["box"])
        time.sleep(0.8)
        values, after = config_values(win)
        shown = {}
        for key in ("ai_context_lines", "ai_first_word_timeout_s", "ai_send_shell_folder"):
            line = scroll_to(win, lambda key=key: rows(win).get(key))
            shown[key] = line.get("value")
        left = all_reset_buttons(win)
        kept = keyring.lookup(url=f"boltty-ai:{kit.CLOUD}@{win.model_url}", username=kit.CLOUD) == KEY
        if label != "Reset page" or listed != ["Shell and folder", "Recent output", "First word"]:
            wrong.append(f"confirm button {label!r}, its lines {listed}")
        if shown != {"ai_context_lines": "50", "ai_first_word_timeout_s": "60", "ai_send_shell_folder": "on"}:
            wrong.append(f"rows show {shown}")
        if left:
            wrong.append(f"Reset still on {left}")
        present = [k for k in ("ai_context_lines", "ai_first_word_timeout_s", "ai_send_shell_folder") if k in values]
        if present:
            wrong.append(f"config.xml still has {present}")
        if after != before or not kept:
            wrong.append(f"models or choices changed {after != before}; keyring item kept {kept}")
    check("S7", not wrong, "; ".join(wrong))


def s8():
    wrong = []
    with window(scenario="stall") as win:
        open_ai_page(win)
        type_field(win, "ai_idle_timeout_s", "5")
        type_field(win, "ai_max_tokens", "1000")
        type_field(win, "ai_block_lines", "10")
        win.key("Escape")
        tab = win.pane_of(0)
        win.owner.call(
            4, "ai_ask", tab_id=tab, feature="ask", text="stall here", attach=None, branch="main", model=kit.LOCAL
        )
        turn = None
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline and not turn:
            turns = win.owner.call(4, "ai_conversation", tab_id=tab).get("turns", [])
            if turns and turns[-1].get("role") == "assistant" and turns[-1].get("state") not in (None, "streaming"):
                turn = turns[-1]
            time.sleep(0.25)
        posts = win.model_log.completions()
        end = win.model_log.wait_end(posts[-1]["id"], 2) if posts else None
        gap = (
            end["disconnect_t"] - end["first_byte_t"]
            if end and end.get("disconnect_t") and end.get("first_byte_t")
            else None
        )
        if (
            (turn or {}).get("error") != "The model stopped answering (5 s without a word)"
            or gap is None
            or not 5 <= gap <= 7
        ):
            wrong.append(f"stall: turn {turn}, disconnect {gap} s after the first byte")
        win.fake.set_scenario("echo")
        win.send(0, "for i in $(seq 1 40); do printf 'block-%02d\\n' $i; done\r")
        time.sleep(1.5)
        listed = win.owner.call(1, "list_blocks", tab_id=tab, after=None, limit=64).get("blocks", [])
        command = listed[-1].get("command_id") if listed else None
        win.owner.call(
            4,
            "ai_ask",
            tab_id=tab,
            feature="panel",
            text="what is this?",
            attach=command,
            branch="main",
            model=kit.LOCAL,
        )
        kit.wait_for(lambda: len(win.model_log.completions()) > len(posts), 10)
        body = json.dumps(win.model_log.completions()[-1].get("body"))
        numbers = sorted({int(n) for n in re.findall(r"block-(\d{2})", body)})
        if '"max_tokens": 1000' not in body:
            wrong.append("the request's body lacks max_tokens 1000")
        if numbers != list(range(31, 41)):
            wrong.append(f"the attached block sent block numbers {numbers}")
    check("S8", not wrong, "; ".join(wrong))


CHECKS = {"S1": s1, "S2": s2, "S3": s3, "S4": s4, "S5": s5, "S6": s6, "S7": s7, "S8": s8}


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
            subprocess.CalledProcessError,
            ET.ParseError,
        ) as error:
            if number not in results:
                check(number, False, str(error))
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
