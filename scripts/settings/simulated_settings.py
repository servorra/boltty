"""A simulated boltty-gpui with the Settings window, for G4's gates without the real one.

It extends the floating simulation (so the main window and the popovers still work) with a Settings window opened by
Ctrl+, in the layout of Y26 (draw_settings.py): a section list of seven pages, a title bar with Close, rows that
change the config file the way the rulebook's Settings do, the Font size stepper, the Terminal font menu (the popover
screen `font-menu`), a footer with "Open settings file", a body that scrolls with the wheel, and the `settings` screen
of the control record with G4's additions (RECORD.md). Escape closes the font menu, else Settings; so does Close.
The planted faults (a `fault` switch):
  row-padding                   every row's text two device px too far right (the design gate)
  setting-not-written           the Animations switch changes on screen and never reaches the config file
  switch-hit-larger             a switch's hit box four device px larger than drawn
  page-control-out-of-tab-order the first field, switch or slider of a page is left out of the Tab order
"""

import json
import math
import sys
import tempfile
from pathlib import Path

import numpy as np

SCRIPT_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPT_DIR))
sys.path.insert(0, str(SCRIPT_DIR.parent / "floating"))
sys.path.insert(0, str(SCRIPT_DIR.parent / "window-chrome"))
import config_model
import draw_settings
import expected_settings
from chrome_harness import latest_landmarks
from simulated_floating import SimFloatingWindow

SETTINGS_FAULTS = (
    "row-padding",
    "setting-not-written",
    "switch-hit-larger",
    "page-control-out-of-tab-order",
)
WHEEL_NOTCH_LOGICAL_PX = 48  # what one wheel notch scrolls
UNWRITTEN_ROW = (
    "Animations"  # the row the setting-not-written fault leaves out of the config file
)
FIELD_KINDS = ("field", "switch", "slider")
FONT_SIZE_RANGE = (8, 32)  # the stepper's range (gate_settings_layout.py L11)
MENU_SCREEN = "font-menu"


class SimSettingsWindow(SimFloatingWindow):
    def __init__(self, scale, theme="graphite-dark", fault=None, config_path=None):
        self.settings_fault = fault if fault in SETTINGS_FAULTS else None
        self.settings_open, self.page, self.scroll = False, "General", 0
        self.menu_open, self.menu_return = False, None
        self.texts, self.select_all, self.error, self.shown = {}, False, "", None
        self.settings_expected = expected_settings.build(scale, theme)
        # Without a config_path the settings file lives in a scratch folder of the window's own. close() removes it;
        # so does Python when the window is dropped or the program ends, for a caller that fails or never closes.
        self.scratch = None if config_path else tempfile.TemporaryDirectory(prefix="settings-sim-")
        self.config_path = Path(config_path) if config_path else Path(self.scratch.name) / "config.json"
        self.config = config_model.initial_config()
        config_model.write_config(self.config_path, self.config)
        self.file_seen = dict(self.config)
        self.marks_written = set()
        super().__init__(scale, theme, None if self.settings_fault else fault)
        self._rebuild()
        self._record()

    def close(self):
        super().close()
        if self.scratch:
            self.scratch.cleanup()

    # -- the window --------------------------------------------------------------------------------------------

    def _rebuild(self):
        values = {**self.config, **self.texts}
        self.shown = draw_settings.Settings(
            self.settings_expected,
            (self.pw, self.ph),
            self.page,
            values,
            self.scroll,
            self.settings_fault,
            self.menu_open,
        )
        self.scroll = self.shown.scroll
        if self.menu_open and self.shown.menu is None:
            self.menu_open = False

    def _menu_items(self):
        return self.shown.menu["items"] if self.menu_open and self.shown.menu else []

    def _controls(self):
        if self.settings_open:
            return self._menu_items() or self.shown.controls
        return super()._controls()

    def _states(self):
        states = super()._states()
        if self.settings_open and self.menu_open:
            # The page behind the open menu takes no pointer: its controls rest.
            for control in self.shown.controls:
                states.setdefault(control["id"], "rest")
        return states

    def _hit_box(self, control):
        box = control["box"]
        if (
            self.settings_open
            and control["kind"] == "switch"
            and self.settings_fault == "switch-hit-larger"
        ):
            return [box[0] - 2, box[1] - 2, box[2] + 4, box[3] + 4]
        return super()._hit_box(control)

    def _under_pointer(self):
        if not self.settings_open:
            return super()._under_pointer()
        px, py = self.pointer
        for control in self._controls():
            x, y, w, h = self._hit_box(control)
            if control["visible"] and x <= px < x + w and y <= py < y + h:
                return control
        return None

    # -- the record --------------------------------------------------------------------------------------------

    def _sync_config(self):
        """Live reload: a change to the config file made from outside is taken up."""
        current = config_model.read_config(self.config_path)
        if current != self.file_seen:
            self.config, self.file_seen = dict(current), dict(current)
            self._rebuild()
            self._record()

    def screen(self, name):
        self._sync_config()
        return super().screen(name)

    def _record(self):
        super()._record()
        if self.shown is None:
            return
        states = self._states()
        lines = [self._settings_line(states), self._menu_line(states)]
        banner = {
            "record": "landmark",
            "name": "error-banner",
            "index": 0,
            "box": [0, 0, 0, 0],
            "text": "",
        }
        if self.error and self.settings_open:
            footer, height = self.shown.footer, round(self.shown.s * 30)
            banner.update(
                box=[footer[0], footer[1] - height, footer[2], height],
                text=self.error,
            )
        lines.append(banner)
        marks = self.shown.landmarks() if self.settings_open else []
        seen, written = {}, set()
        for name, box, text in marks:
            line = {
                "record": "landmark",
                "name": name,
                "index": seen.get(name, 0),
                "box": box,
            }
            if text is not None:
                line["text"] = text
            lines.append(line)
            written.add((name, line["index"]))
            seen[name] = seen.get(name, 0) + 1
        # A landmark the window no longer shows (a row of another page, everything once Settings closes) is written
        # once more with an empty box, as the real window does for the scrim.
        for name, index in sorted(self.marks_written - written):
            lines.append(
                {
                    "record": "landmark",
                    "name": name,
                    "index": index,
                    "box": [0, 0, 0, 0],
                }
            )
        self.marks_written = written
        for line in lines:
            key = (
                line["screen"]
                if line["record"] == "screen"
                else f"landmark {line['name']} {line['index']}"
            )
            text = json.dumps(line, sort_keys=True)
            if self._last.get(key) != text:
                self._last[key] = text
                self._records.append(line)
                self.frames += 1

    def _control_line(self, control, states):
        line = {
            "id": control["id"],
            "kind": control["kind"],
            "label": control["label"],
            "box": control["box"],
            "hit": control["box"],
            "state": states[control["id"]],
            "enabled": True,
            "tab": True,
            "group": control["group"],
            "axis": control["axis"],
            "checked": control["checked"],
            "primary": False,
            "label_box": control["label_box"],
            "icon": control["icon"],
            "visible": control["visible"],
        }
        for extra in ("field_text", "value", "min", "max"):
            if extra in control:
                line[extra] = control[extra]
        return line

    def _settings_line(self, states):
        controls = []
        if self.settings_open:
            controls = [self._control_line(c, states) for c in self.shown.controls]
        return {
            "record": "screen",
            "screen": "settings",
            "scale": self.scale,
            "page": self.page,
            "scroll": {"top": self.scroll, "max": self.shown.max_scroll},
            "popover": None,
            "focus": self.focus_id
            if self.settings_open and not self.menu_open
            else None,
            "keyboard": self.keyboard,
            "controls": controls,
        }

    def _menu_line(self, states):
        line = {
            "record": "screen",
            "screen": MENU_SCREEN,
            "scale": self.scale,
            "focus": None,
            "keyboard": self.keyboard,
            "popover": None,
            "controls": [],
        }
        if self.settings_open and self.menu_open:
            menu = self.shown.menu
            line["popover"] = {
                "box": menu["box"],
                "opener": menu["opener"],
                "opener_id": self.menu_return,
                "opener_pane": None,
            }
            line["focus"] = self.focus_id
            line["controls"] = [self._control_line(c, states) for c in menu["items"]]
        return line

    def _activate(self, control, via):
        if not self.settings_open:
            return super()._activate(control, via)
        self._records.append(
            {
                "record": "activate",
                "screen": MENU_SCREEN if self.menu_open else "settings",
                "id": control["id"],
                "label": control["label"],
                "via": via,
            }
        )
        self._apply(control, via)

    # -- what a control does -----------------------------------------------------------------------------------

    def _row_of(self, control):
        group = control["group"] or ""
        if group == "font-menu-rows":
            group = "row:font_family"
        key = group[4:] if group.startswith("row:") else None
        return next(
            (r for r in config_model.ROWS if r["key"] == key), None
        ) or config_model.row_for(control["label"])

    def _store(self, row, value):
        self.config[row["key"]] = value
        if not (
            self.settings_fault == "setting-not-written"
            and row["label"] == UNWRITTEN_ROW
        ):
            config_model.write_config(self.config_path, self.config)

    def _close_settings(self):
        self.settings_open, self.menu_open = False, False
        self.focus_id = self.return_focus
        self.keyboard = self.focus_id is not None

    def _close_menu(self):
        """Closes the font menu; the focus goes back to its opener, from the keyboard if it came from there."""
        self.menu_open = False
        self.focus_id = self.menu_return
        self.keyboard = self.keyboard and self.focus_id is not None
        self._rebuild()

    def _apply(self, control, via):
        kind, group = control["kind"], control["group"] or ""
        if group == "settings-pages":
            self.page, self.scroll, self.focus_id = control["label"], 0, None
        elif kind == "icon-button" and control["label"] == "Close":
            self._close_settings()
            return
        elif kind == "menu-item":
            self._store(self._row_of(control), control["label"])
            self._close_menu()
            if via == "release":
                self.focus_id, self.keyboard = None, False
        elif group == "row:font_family":
            self.menu_open, self.menu_return = True, control["id"]
            self.focus_id = None
        elif group == "row:font_size":
            row = self._row_of(control)
            value = float(self.config[row["key"]])
            low, high = FONT_SIZE_RANGE
            # One whole step from the value now: 14.67 steps up to 15, down to 14.
            step = (
                math.floor(value) + 1
                if control["label"] == "+"
                else math.ceil(value) - 1
            )
            self._store(row, min(max(step, low), high))
        elif kind == "switch":
            row = self._row_of(control)
            self._store(row, not self.config[row["key"]])
        elif kind == "segment":
            row = self._row_of(control)
            self._store(row, config_model.value_for(row, control["label"]))
        elif kind == "slider":
            row = self._row_of(control)
            x, _, w, _ = control["box"]
            share = min(max((self.pointer[0] - x) / max(w - 1, 1), 0.0), 1.0)
            self._store(
                row,
                round(control["min"] + share * (control["max"] - control["min"]), 3),
            )
        self._rebuild()

    def _commit_field(self, control):
        row = self._row_of(control)
        text = self.texts.pop(row["key"], None)
        if text is None:
            return
        try:
            self._store(row, config_model.coerce(row, text))
            self.error = ""
        except ValueError:
            self.error = f"config line 1: {row['key']} is not a number"
        self._rebuild()

    # -- input -------------------------------------------------------------------------------------------------

    def x(self, *args):
        if self.settings_open and args[0] == "click" and args[1] in ("4", "5"):
            if not self.menu_open:
                step = round(WHEEL_NOTCH_LOGICAL_PX * self.scale)
                self.scroll += step if args[1] == "5" else -step
                self._rebuild()
            self._record()
            return
        super().x(*args)

    def _mouse_down(self):
        if not self.settings_open:
            return super()._mouse_down()
        control = self._under_pointer()
        if self.menu_open and control is None:
            # A click outside the menu closes it and does nothing else.
            self._close_menu()
            self.focus_id, self.keyboard, self.pressed = None, False, None
            return
        self.pressed = control["id"] if control else None
        self.keyboard = False
        if control and control["kind"] == "field":
            self.focus_id, self.select_all = control["id"], True
        else:
            if self.focus_id is not None and self._field_in_edit():
                self._commit_field(self._by_id(self.focus_id))
            if not self.menu_open:
                self.focus_id = None

    def _mouse_up(self):
        if not self.settings_open:
            return super()._mouse_up()
        control = self._under_pointer()
        if (
            self.pressed
            and control
            and control["id"] == self.pressed
            and control["kind"] != "field"
        ):
            self._activate(control, "release")
        self.pressed = None

    def _by_id(self, ident):
        return next(
            (c for c in self._menu_items() + self.shown.controls if c["id"] == ident),
            None,
        )

    def _field_in_edit(self):
        control = self._by_id(self.focus_id)
        return bool(
            control
            and control["kind"] == "field"
            and self._row_of(control)["key"] in self.texts
        )

    def _ensure_visible(self):
        """Scrolls the body so the focused control's whole row is in view, not just the control: a control left
        flush with the body's edge would have its focus ring and its segment tray cut off by the title bar or the
        footer."""
        control = self._by_id(self.focus_id)
        if not control or control["header"]:
            return
        body = self.shown.body
        y, h = control["box"][1], control["box"][3]
        middle = y + h // 2
        row = next(
            (r["box"] for r in self.shown.rows if r["box"][1] <= middle < r["box"][1] + r["box"][3]),
            control["box"],
        )
        top, bottom = row[1], row[1] + row[3]
        if top < body[1]:
            self.scroll += top - body[1]
        elif bottom > body[1] + body[3]:
            self.scroll += bottom - (body[1] + body[3])
        else:
            return
        self._rebuild()

    def _order(self):
        """Tab order is reading order, a column at a time: the section list, then the page as laid out (so a
        scrolled body keeps its order), then the footer's button; in the open font menu, its items top to bottom."""
        if not self.settings_open:
            return super()._order()
        if self.menu_open:
            return [
                c["id"] for c in sorted(self._menu_items(), key=lambda c: c["box"][1])
            ]
        enabled = [c for c in self.shown.controls if c["enabled"]]
        def part(c):
            if c["kind"] == "list-row" and c.get("group") == "settings-pages":
                return 0
            if c["kind"] == "button" and c["label"] == "Open settings file":
                return 2
            return 1

        ordered = sorted(
            enabled,
            key=lambda c: (
                part(c),
                round(c["box"][1] + (0 if c["header"] else self.scroll)),
                round(c["box"][0]),
            ),
        )
        order = [c["id"] for c in ordered]
        if self.settings_fault == "page-control-out-of-tab-order":
            skip = next((c["id"] for c in ordered if c["kind"] in FIELD_KINDS), None)
            order = [i for i in order if i != skip]
        return order

    def _key(self, name):
        if name == "ctrl+comma" and not self.popover:
            if not self.settings_open:
                self.return_focus = self.focus_id
            self.settings_open, self.focus_id, self.menu_open = True, None, False
            self.page, self.scroll, self.keyboard = "General", 0, False
            self._rebuild()
        elif not self.settings_open:
            super()._key(name)
        elif name == "Escape":
            if self.menu_open:
                self._close_menu()
            elif self._field_in_edit():
                self.texts.pop(self._row_of(self._by_id(self.focus_id))["key"], None)
                self._rebuild()
            else:
                self._close_settings()
        elif self.menu_open and name in ("Down", "Up"):
            # In the open menu the arrows move among its items, from none focused to the first.
            self._arrow(name)
        elif name == "ctrl+a":
            self.select_all = True
        elif name in ("Return", "space") and self._by_id(self.focus_id):
            control = self._by_id(self.focus_id)
            if control["kind"] == "field":
                self._commit_field(control)
            else:
                self._activate(control, "key")
        elif name in ("Tab", "shift+Tab"):
            self._step(self._order(), name == "Tab")
            self._ensure_visible()
            self._rebuild()
        else:
            super()._key(name)
            self._ensure_visible()
            self._rebuild()

    def type(self, text):
        control = self._by_id(self.focus_id) if self.settings_open else None
        if not (control and control["kind"] == "field"):
            return super().type(text) if not self.settings_open else None
        key = self._row_of(control)["key"]
        current = (
            ""
            if self.select_all
            else self.texts.get(key, config_model.display_text(self.config[key]))
        )
        self.texts[key], self.select_all = current + text, False
        self._rebuild()
        self._record()

    # -- what the gates read -----------------------------------------------------------------------------------

    def landmarks(self):
        return latest_landmarks(self._records)

    def shot(self, name):
        image = super().shot(name)
        if not self.settings_open:
            return image
        canvas = draw_settings.ClippedCanvas(self.pw, self.ph, 0)
        canvas.array = image.astype(float)
        draw_settings.draw_page(
            canvas,
            self.theme,
            self.settings_expected,
            self.shown,
            self._states(),
            self.keyboard,
        )
        return np.clip(canvas.array + 0.5, 0, 255).astype(int)
