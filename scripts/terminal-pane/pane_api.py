"""What the terminal-pane gates read from a boltty-gpui window's session server, and the few acts they share.

Pane text, the rows the view shows, the cursor and the command blocks come from the server's owner API (screen v4,
list_blocks v1, input v3) through a side_window.SideWindow. `screen` gives the history and the rows visible at the
current scroll position, so a "view" here is what the pane shows, not the window's pixels.
"""

import base64
import time

from chrome_harness import Fail, until


def wait_for(test, seconds):
    """True once `test()` is true, polling for at most `seconds`; False if it never was."""
    try:
        until(test, "condition", timeout=seconds)
        return True
    except Fail:
        return False


def screen(win, pane, offset=0, limit=64):
    return win.owner.call(
        4, "screen", tab_id=pane, history_offset=offset, history_limit=limit
    )


def view(win, pane):
    """The rows the pane shows at its current scroll position."""
    return screen(win, pane)["lines"]


def all_rows(win, pane):
    """(history, history length, screen rows, row count, column count). The history is read whole, page by page;
    the screen rows are the bottom ones only while the view is at the bottom."""
    first = screen(win, pane)
    total = first["history"]["total"]
    rows = list(first["history"]["lines"])
    while len(rows) < total:
        rows += screen(win, pane, offset=len(rows))["history"]["lines"]
    return rows[:total], total, first["lines"], first["rows"], first["cols"]


def rows_of(win, pane):
    """Every row of the pane, history then screen (the view at the bottom)."""
    history, _, lines, _, _ = all_rows(win, pane)
    return history + lines


def pane_text(win, pane):
    return "\n".join(rows_of(win, pane))


def cols(win, pane):
    return screen(win, pane)["cols"]


def cursor_row_text(win, pane):
    """The text of the row the shell's cursor is on, or None while there is no cursor."""
    reply = screen(win, pane)
    cursor = reply.get("cursor")
    if not cursor:
        return None
    return reply["lines"][cursor[0]]


def blocks(win, pane):
    """Every command block the server keeps for the pane, oldest first."""
    found, after = [], None
    while True:
        reply = win.owner.call(1, "list_blocks", tab_id=pane, limit=64, after=after)
        found += reply["blocks"]
        if not reply.get("has_more"):
            return found
        after = reply["next_after"]


def to_shell(win, pane, data):
    """Bytes straight to the pane's program, past the window and its command input."""
    win.owner.call(3, "input", tab_id=pane, data=base64.b64encode(data).decode())


def click_output(win, index):
    """A click in the upper quarter of pane landmark `index`, clear of the command input along its bottom."""
    box = win.landmark_box("pane", index)
    if not box or box[2] <= 0:
        raise Fail(f"no pane landmark {index} on screen")
    win.move(box[0] + box[2] / 2, box[1] + box[3] / 4)
    time.sleep(0.15)
    win.x("click", "1")
    time.sleep(0.4)
    win.away()
