#!/usr/bin/python3
"""Gate for Settings > Sessions, Kept output: how much of what programs print the session server keeps.

Usage: gate_kept_settings.py [--app PATH] [--fault NAME] [--only KS1|...|KS4] [--keep]

Record contract (screen "settings"): the rows shell_output_mib and finished_output_mib, each a field in group row:KEY,
and the landmark settings-group-label with the group's name as its text. The error banner is the landmark error-banner.

Expected results, fixed before the run:
  KS1 place     The two rows follow each other, after log_keep_days and before restore_layout, under the label "Kept
                output"; they show 1 and 64 with neither key in the file, and opening the page writes nothing.
                Fault kept-rows-ungrouped.
  KS2 written   Shell output takes 8 and 2, Finished commands' output 0, 4096 and 16: each is in the file as typed. Reset
                to default takes a row's key out and leaves the other's; Reset page to defaults takes out both.
                Fault kept-rows-not-written.
  KS3 refused   Shell output 0 and 9: "Shell output takes a number from 1 to 8."; Finished commands' output 1, 15 and
                4097: "Finished commands' output takes 0 (no limit) or a number from 16 to 4096.". The banner says so
                and config.xml stays byte for byte as it was. Fault kept-rows-take-any.
  KS4 bad file  shell_output_mib 9 and, in a window of its own, finished_output_mib 15 in the file: the window's
                standard error and Settings' banner have the setting's sentence. Fault kept-range-unchecked.

Prints one "PASS KSn name" or "FAIL KSn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Window faults go
in BOLTTY_CONTROL_FAULT (--fault NAME).
"""

import sys

import rows_kit as kit

SHELL, FINISHED = "shell_output_mib", "finished_output_mib"
REFUSED = {
    SHELL: ("Shell output takes a number from 1 to 8.", ("0", "9")),
    FINISHED: ("Finished commands' output takes 0 (no limit) or a number from 16 to 4096.", ("1", "15", "4097")),
}
BAD_FILE = (
    (SHELL, 9, "shell_output_mib must be an integer between 1 and 8"),
    (FINISHED, 15, "finished_output_mib must be 0 (no limit) or an integer between 16 and 4096"),
)
FAULTS = {
    "kept-rows-ungrouped": "KS1",
    "kept-rows-not-written": "KS2",
    "kept-rows-take-any": "KS3",
    "kept-range-unchecked": "KS4",
}
GATE = kit.Gate(
    names={"KS1": "place", "KS2": "written", "KS3": "refused", "KS4": "bad-file"},
    faults=FAULTS,
)


def field(win, key):
    return kit.reach(win, f"row:{key}", kind="field")


def labels(win):
    """The texts of the group labels in view."""
    lines = win.landmark_lines("settings-group-label").values()
    return [line.get("text") for line in lines if any(line.get("box") or [0, 0, 0, 0])]


def ks1():
    wrong = []
    with GATE.window() as win:
        before = kit.raw(win)
        kit.open_page(win, "Sessions")
        groups = [str(c.get("group") or "") for c in kit.ui.controls(win)]
        order = list(dict.fromkeys(group[4:] for group in groups if group.startswith("row:")))
        want = ["log_keep_days", SHELL, FINISHED, "restore_layout"]
        at = order.index(SHELL) if SHELL in order else 1
        if order[at - 1 : at + 3] != want:
            wrong.append(f"the rows come as {order}, want {want} in it")
        for key, value in ((SHELL, "1"), (FINISHED, "64")):
            field(win, key)
            if kit.row_value(win, key) != value:
                wrong.append(f"{key} shows {kit.row_value(win, key)!r}, want {value!r}")
        seen = set()
        kit.sweep(win, lambda: seen.update(labels(win)))
        if "Kept output" not in seen:
            wrong.append(f"no label Kept output among {sorted(map(str, seen))}")
        kit.unchanged(wrong, "opening the page", win, before)
    return wrong


def ks2():
    wrong = []
    with GATE.window() as win:
        kit.open_page(win, "Sessions")
        for key, values in ((SHELL, ("8", "2")), (FINISHED, ("0", "4096", "16"))):
            for value in values:
                kit.type_into(win, field(win, key), value)
                kit.expect(wrong, f"{key} {value}", lambda key=key: kit.text_of(win, key), value)
        both = lambda: (kit.text_of(win, SHELL), kit.text_of(win, FINISHED))
        kit.click(win, kit.reach(win, f"row:{SHELL}", "Reset to default"))
        kit.expect(wrong, "Reset to default on Shell output", both, (None, "16"))
        kit.type_into(win, field(win, SHELL), "4")
        kit.expect(wrong, "both changed", both, ("4", "16"))
        kit.page_reset(win)
        kit.expect(wrong, "Reset page to defaults", both, (None, None))
    return wrong


def ks3():
    wrong = []
    with GATE.window({SHELL: 3, FINISHED: 32}) as win:
        before = kit.raw(win)
        kit.open_page(win, "Sessions")
        for key, (words, values) in REFUSED.items():
            for value in values:
                kit.type_into(win, field(win, key), value)
                if not kit.settles(lambda words=words: words in kit.banner(win), True)[0]:
                    wrong.append(f"{key} {value}: the banner says {kit.banner(win)!r}, want {words!r}")
                kit.unchanged(wrong, f"{key} {value}", win, before)
    return wrong


def ks4():
    wrong = []
    for key, value, words in BAD_FILE:
        with GATE.window({key: value}) as win:
            kit.settles(lambda win=win, words=words: words in win.errors(), True, 5)
            printed = win.errors()
            kit.open_page(win, "Sessions")
            for where, text in (("standard error", printed), ("Settings", kit.banner(win))):
                if words not in text:
                    wrong.append(f"{key} {value}: {where} says {text[-200:]!r}, want {words!r}")
    return wrong


if __name__ == "__main__":
    sys.exit(GATE.run({"KS1": ks1, "KS2": ks2, "KS3": ks3, "KS4": ks4}))
