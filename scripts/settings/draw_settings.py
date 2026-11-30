"""Lays out and draws G4's Settings window in the layout of Y26 from expected_settings.py's values: a scrim over the
whole window, the panel with its section list on the left, the open page's title bar with its Close button, the
page's rows with dividers between the rows of a group, the footer with its button, and the font menu.

Used by simulated_settings.py to give the gates a window to run on, and by gate-settings.sh to write the committed
fixtures. The layout is a stand-in with the right sizes: every size, padding and gap comes from the expected values,
the positions and the line boxes of the text are this file's choice. Nothing here reads the program under test.
"""

import json
import math
import sys
from pathlib import Path

import numpy as np
from fontTools.ttLib import TTFont

SCRIPT_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPT_DIR))
sys.path.insert(0, str(SCRIPT_DIR.parent / "window-chrome"))
sys.path.insert(0, str(SCRIPT_DIR.parent / "floating"))
import config_model
import draw_chrome_reference as chrome_draw
import draw_floating
import expected as chrome_expected

# The page's title and the section list's heading are set in SemiBold; the chrome drawing only knows Regular and
# Medium, so the SemiBold file is added to its table.
chrome_draw.FONTS.setdefault(600, chrome_expected.FONT_FILES[600])

round_half_up = chrome_draw.round_half_up
ROWS = json.loads((SCRIPT_DIR / "rows.json").read_text(encoding="utf-8"))
PAGES = ROWS["pages"]
# Logical px: the line boxes of a row's title and description, a group label, a heading (16 px) and the footer's text.
TITLE_LINE, DESCRIPTION_LINE, LABEL_LINE, HEADING_LINE, FOOTER_LINE = 16, 14, 16, 20, 16
FIRST_PAGE_ID, FIRST_ROW_ID, FIRST_OPTION_ID = 10, 200, 400
CLOSE_ID, OPEN_FILE_ID, FIRST_MENU_ID = 900, 901, 1500
# Logical px: the widths of the row controls, the simulation's own choice.
FIELD_WIDTH, SLIDER_WIDTH, SWITCH_WIDTH, MENU_BUTTON_WIDTH = 120, 160, 40, 180
STEPPER_VALUE_WIDTH, STEPPER_GAP = 44, 4
SEGMENT_PAD, TRAY_PAD, SEGMENT_GAP = 12, 2, 2
MENU_OFFSET = 4  # logical px between the font menu's opener and the menu
FOOTER_TEXT = "Changes apply and save as you go."
OPEN_FILE = "Open settings file"
# The font menu's families. The simulation has no fontconfig to ask, so it shows a fixed list: the two families
# Boltty bundles and Liberation Mono, which stands in for an installed one; sorted without regard to case, as the real
# menu is.
FONT_FAMILIES = tuple(
    sorted(("JetBrains Mono", "Geist Mono", "Liberation Mono"), key=str.casefold)
)
GROUPS = {  # the group label above a row, where one starts a group
    "AI features": "Startup",
    "Tabs": "Layout",
    "Tools panel": "Panels",
    "Follow the system": "Theme",
    "Font size": "Text",
    "Opacity": "Window",
    "Cursor blink": "Cursor",
    "Clipboard writes": "Clipboard",
    "Dictionary": "Compose",
    "New agent panes": "New panes",
    "Save history": "History",
}
ROW_SHIFT_PX = 2  # the planted fault row-padding: every row's text this far to the right (device px)
TRAY_HEIGHT = chrome_expected.load_tokens()["switcher_pill"]["height"]["px"]
_FONT_METRICS = {}


def metrics(weight):
    """(ascender, cap height) of the Inter file of a weight, as shares of the em."""
    if weight not in _FONT_METRICS:
        font = TTFont(str(chrome_draw.FONTS[weight]))
        glyf = font["glyf"]
        glyph = glyf[font.getBestCmap()[ord("H")]]
        glyph.recalcBounds(glyf)
        em = font["head"].unitsPerEm
        _FONT_METRICS[weight] = (font["hhea"].ascent / em, glyph.yMax / em)
    return _FONT_METRICS[weight]


def option_width(label, px):
    return round_half_up(
        chrome_draw.text_width(label, 400, px) + 2 * SEGMENT_PAD * px / 11.5
    )


class Placer:
    """Gives chrome_draw.Layout's content placing to controls that are not in a Layout."""

    def __init__(self, expected):
        self.scale, self.expected = expected["scale"], expected

    _place_content = chrome_draw.Layout._place_content


def device(expected, name, key="device_rounded"):
    return expected["settings"][name][key]


def shifted(box, dy):
    return [box[0], box[1] + dy, box[2], box[3]]


class Settings:
    """One Settings page at one scroll position, in device pixels: boxes, controls, landmarks, scrolling, and the
    font menu while it is open."""

    def __init__(
        self, expected, window, page, values, scroll=0, fault=None, menu_open=False
    ):
        self.e, self.s, self.page, self.values, self.fault = (
            expected,
            expected["scale"],
            page,
            values,
            fault,
        )
        self.window = window
        self.controls, self.rows, self.labels, self.dividers = [], [], [], []
        self.menu = None
        self._build_frame()
        self._build_nav()
        self._build_bars()
        self.content = self._build_page()
        self.max_scroll = max(0, self.content - self.body[3])
        self.scroll = min(max(scroll, 0), self.max_scroll)
        self._apply_scroll()
        if menu_open:
            self._build_menu()

    def px(self, logical):
        return round_half_up(logical * self.s)

    # -- frame -------------------------------------------------------------------------------------------------

    def _build_frame(self):
        s, e = self.s, self.e
        width_px, height_px = self.window
        margin = e["settings"]["panel_margin"]["logical"]
        width = round_half_up(
            min(width_px / s - 2 * margin, e["settings"]["panel_width"]["logical"]) * s
        )
        height = round_half_up(
            min(
                height_px / s - 2 * margin, e["settings"]["panel_height_max"]["logical"]
            )
            * s
        )
        x, y = (width_px - width) // 2, (height_px - height) // 2
        self.panel = [x, y, width, height]
        self.scrim = [0, 0, width_px, height_px]
        nav_w = device(e, "nav_width")
        self.nav = [x, y, nav_w, height]
        left = x + nav_w
        self.column = [left, y, x + width - left, height]
        header_h, footer_h = device(e, "header_height"), device(e, "footer_height")
        self.header = [left, y, self.column[2], header_h]
        self.footer = [left, y + height - footer_h, self.column[2], footer_h]
        self.body = [left, y + header_h, self.column[2], height - header_h - footer_h]

    def _build_nav(self):
        e = self.e
        settings = e["settings"]
        x, y, nav_w, _ = self.nav
        pad_x = device(e, "nav_padding_x")
        pad_y = settings["nav_padding_y"]["logical"]
        inset = settings["nav_heading_inset"]["logical"]
        self.heading = [
            x + self.px(settings["nav_padding_x"]["logical"] + inset),
            y + self.px(pad_y),
            nav_w - 2 * self.px(settings["nav_padding_x"]["logical"] + inset),
            self.px(HEADING_LINE),
        ]
        first = pad_y + HEADING_LINE + settings["nav_heading_gap"]["logical"]
        pitch = settings["nav_item_height"]["logical"] + settings["nav_gap"]["logical"]
        height = device(e, "nav_item_height")
        for index, name in enumerate(PAGES):
            self._add(
                "list-row",
                name,
                [
                    x + pad_x,
                    y + self.px(first + index * pitch),
                    nav_w - 2 * pad_x,
                    height,
                ],
                FIRST_PAGE_ID + index,
                header=True,
                group="settings-pages",
                axis="vertical",
                checked=name == self.page,
                icon_logical=True,
            )

    def _build_bars(self):
        """The title bar's Close button and the footer's button; neither scrolls."""
        e = self.e
        left, top, width, header_h = self.header
        size = e["controls"]["icon-button"]["height"]["device_rounded"]
        self._add(
            "icon-button",
            "Close",
            [
                left + width - device(e, "close_inset") - size,
                top + (header_h - size) // 2,
                size,
                size,
            ],
            CLOSE_ID,
            header=True,
        )
        _, foot_top, _, footer_h = self.footer
        height = e["controls"]["button"]["height"]["device_rounded"]
        px = e["controls"]["button"]["text_px"] * self.s
        button_w = round_half_up(
            chrome_draw.text_width(OPEN_FILE, 400, px) + 2 * 12 * self.s
        )
        self._add(
            "button",
            OPEN_FILE,
            [
                left + width - device(e, "footer_button_inset") - button_w,
                foot_top + (footer_h - height) // 2,
                button_w,
                height,
            ],
            OPEN_FILE_ID,
            header=True,
        )

    # -- page --------------------------------------------------------------------------------------------------

    def _add(self, kind, label, box, ident, header=False, **extra):
        control = {
            "id": ident,
            "kind": kind,
            "label": label,
            "box": box,
            "enabled": True,
            "group": None,
            "axis": None,
            "checked": None,
            "primary": False,
            "label_box": None,
            "icon": None,
            "header": header,
        }
        control.update(extra)
        Placer(self.e)._place_content(control)
        if kind in ("field", "slider"):
            control["label_box"] = (
                None  # the label is the row's title; the field's text is drawn on its own
            )
        self.controls.append(control)
        return control

    def _build_page(self):
        """The page's group labels, rows and dividers below the title bar; returns the page's height in device px."""
        e = self.e
        left = self.body[0] + device(e, "padding_side")
        width = self.body[2] - 2 * device(e, "padding_side")
        y = self.body[1] + device(e, "padding_top")
        rows = [(i, r) for i, r in enumerate(ROWS["rows"]) if r["page"] == self.page]
        first = True
        for index, row in rows:
            label = GROUPS.get(row["label"])
            if label:
                y += 0 if first else device(e, "group_gap")
                self.labels.append(
                    {"text": label, "box": [left, y, width, self.px(LABEL_LINE)]}
                )
                y += self.px(LABEL_LINE) + device(e, "group_label_gap")
            elif not first:
                # Between two rows of one group: one device pixel in the border colour.
                self.dividers.append([left, y, width, 1])
                y += 1
            first = False
            lines = self._description_lines(row, width)
            height = max(
                device(e, "row_min_height"),
                2 * device(e, "row_padding_y")
                + self.px(TITLE_LINE)
                + device(e, "title_gap")
                + len(lines) * self.px(DESCRIPTION_LINE),
            )
            self._row(index, row, [left, y, width, height], lines)
            y += height
        return y + device(e, "padding_bottom") - self.body[1]

    def _control_width(self, row):
        """The device px the row's control takes at the row's right, a segmented row's tray included."""
        s, e = self.s, self.e
        fixed = {
            "switch": SWITCH_WIDTH,
            "field": FIELD_WIDTH,
            "slider": SLIDER_WIDTH,
            "menu": MENU_BUTTON_WIDTH,
        }
        if row["control"] in fixed:
            return self.px(fixed[row["control"]])
        if row["control"] == "stepper":
            button = e["controls"]["button"]["height"]["device_rounded"]
            return 2 * button + self.px(STEPPER_VALUE_WIDTH) + 2 * self.px(STEPPER_GAP)
        px = e["controls"]["segment"]["text_px"] * s
        widths = [option_width(name, px) for name in row["options"]]
        gap, pad = self.px(SEGMENT_GAP), self.px(TRAY_PAD)
        return sum(widths) + (len(widths) - 1) * gap + 2 * pad

    def _description_lines(self, row, width):
        """The description broken into lines at spaces, each fitting between the row's left edge and the gap before
        its control: a description too long for one line wraps and makes its row taller, never runs under the
        control."""
        e = self.e
        room = width - self._control_width(row) - device(e, "control_gap")
        px = e["cap_heights"]["text_desc"]["size_px"] * self.s
        lines = []
        for word in row["description"].split():
            if lines and chrome_draw.text_width(f"{lines[-1]} {word}", 400, px) <= room:
                lines[-1] = f"{lines[-1]} {word}"
            else:
                lines.append(word)
        return lines or [""]

    def _row(self, index, row, box, lines):
        e = self.e
        words = box[2] - self._control_width(row) - device(e, "control_gap")
        self.rows.append(
            {
                "row": row,
                "index": index,
                "box": box,
                "lines": lines,
                "words": words,
                "text_left": box[0]
                + (ROW_SHIFT_PX if self.fault == "row-padding" else 0),
            }
        )
        right = box[0] + box[2]
        mid = box[1] + box[3] // 2
        value = self.values.get(row["key"], row["initial"])
        kind = row["control"]
        ident = FIRST_ROW_ID + index
        if kind in ("switch", "field", "slider"):
            h = e["controls"][kind]["height"]["device_rounded"]
            w = self._control_width(row)
            if kind == "switch":
                # rows.json's inverted switch (AI features) shows the opposite of its key (post_ai).
                extra = {"checked": bool(value) != bool(row.get("inverted"))}
            elif kind == "field":
                extra = {"field_text": config_model.display_text(value)}
            else:
                extra = {"value": float(value), "min": 0.5, "max": 1.0}
            self._add(
                kind, row["label"], [right - w, mid - h // 2, w, h], ident, **extra
            )
        elif kind == "menu":
            h = e["controls"]["button"]["height"]["device_rounded"]
            w = self._control_width(row)
            self._add(
                "button",
                str(value),
                [right - w, mid - h // 2, w, h],
                ident,
                group=f"row:{row['key']}",
            )
        elif kind == "stepper":
            self._stepper(index, row, value, right, mid)
        else:
            self._segments(index, row, value, right, mid)

    def _stepper(self, index, row, value, right, mid):
        """Two buttons, "−" and "+", with the value between them; both carry the value they show."""
        e = self.e
        size = e["controls"]["button"]["height"]["device_rounded"]
        left = right - self._control_width(row)
        between = self.px(STEPPER_VALUE_WIDTH) + 2 * self.px(STEPPER_GAP)
        for place, (label, x) in enumerate((("−", left), ("+", left + size + between))):
            self._add(
                "button",
                label,
                [x, mid - size // 2, size, size],
                FIRST_OPTION_ID + 10 * index + place,
                group=f"row:{row['key']}",
                axis="horizontal",
                value=value,
            )
        self.rows[-1]["stepper_value"] = (
            [
                left + size + self.px(STEPPER_GAP),
                mid - size // 2,
                self.px(STEPPER_VALUE_WIDTH),
                size,
            ],
            config_model.display_text(value),
        )

    def _segments(self, index, row, value, right, mid):
        e = self.e
        px = e["controls"]["segment"]["text_px"] * self.s
        seg_h = e["controls"]["segment"]["height"]["device_rounded"]
        tray_h = self.px(TRAY_HEIGHT)
        pad, gap = self.px(TRAY_PAD), self.px(SEGMENT_GAP)
        widths = [option_width(name, px) for name in row["options"]]
        total = sum(widths) + (len(widths) - 1) * gap + 2 * pad
        left = right - total
        self.rows[-1]["tray"] = [left, mid - tray_h // 2, total, tray_h]
        chosen = config_model.option_for(row, value)
        at = left + pad
        for place, (name, w) in enumerate(zip(row["options"], widths)):
            self._add(
                "segment",
                name,
                [at, mid - seg_h // 2, w, seg_h],
                FIRST_OPTION_ID + 10 * index + place,
                group=f"row:{row['key']}",
                axis="horizontal",
                checked=name == chosen,
            )
            at += w + gap

    # -- the font menu -----------------------------------------------------------------------------------------

    def menu_opener(self):
        return next((c for c in self.controls if c["group"] == "row:font_family"), None)

    def _build_menu(self):
        """The font menu under its opener (above it where the window has no room below), one item per family, the
        one in use checked."""
        e = self.e
        opener = self.menu_opener()
        if opener is None:
            return
        pad = self.px(draw_floating.POPOVER_PADDING)
        item_h = e["controls"]["menu-item"]["height"]["device_rounded"]
        x, y, w, h = opener["box"]
        height = 2 * pad + len(FONT_FAMILIES) * item_h
        top = y + h + self.px(MENU_OFFSET)
        if top + height > self.window[1] - self.px(MENU_OFFSET):
            top = y - self.px(MENU_OFFSET) - height
        items = []
        for place, family in enumerate(FONT_FAMILIES):
            item = {
                "id": FIRST_MENU_ID + place,
                "kind": "menu-item",
                "label": family,
                "box": [x + pad, top + pad + place * item_h, w - 2 * pad, item_h],
                "enabled": True,
                "group": "font-menu-rows",
                "axis": "vertical",
                "checked": family == opener["label"],
                "primary": False,
                "label_box": None,
                "icon": None,
                "header": True,
                "visible": True,
            }
            Placer(e)._place_content(item)
            items.append(item)
        self.menu = {
            "box": [x, top, w, height],
            "opener": list(opener["box"]),
            "items": items,
        }

    # -- scrolling ---------------------------------------------------------------------------------------------

    def _apply_scroll(self):
        dy = -self.scroll
        for control in self.controls:
            if not control["header"]:
                control["box"] = shifted(control["box"], dy)
                for key in ("label_box", "icon"):
                    if control[key]:
                        control[key] = shifted(control[key], dy)
        for row in self.rows:
            row["box"] = shifted(row["box"], dy)
            if "tray" in row:
                row["tray"] = shifted(row["tray"], dy)
            if "stepper_value" in row:
                box, text = row["stepper_value"]
                row["stepper_value"] = (shifted(box, dy), text)
        for label in self.labels:
            label["box"] = shifted(label["box"], dy)
        self.dividers = [shifted(box, dy) for box in self.dividers]
        top, bottom = self.body[1], self.body[1] + self.body[3]
        for control in self.controls:
            _, y, _, h = control["box"]
            control["visible"] = control["header"] or (y >= top and y + h <= bottom)

    # -- landmarks ---------------------------------------------------------------------------------------------

    def title_box(self):
        line = self.px(HEADING_LINE)
        px = self.e["settings"]["title_size"]["device"]
        left = self.header[0] + device(self.e, "title_inset")
        return [
            left,
            self.header[1] + (self.header[3] - line) // 2,
            round_half_up(chrome_draw.text_width(self.page, 600, px)),
            line,
        ]

    def text_boxes(self, row):
        """(title box, description box) of a row: the title's line box and the description's lines."""
        e = self.e
        x, y, _, _ = row["box"]
        left = row["text_left"]
        top = y + device(e, "row_padding_y")
        title_h, desc_h = self.px(TITLE_LINE), self.px(DESCRIPTION_LINE)
        width = row["words"] - (left - x)
        return (
            [left, top, width, title_h],
            [
                left,
                top + title_h + device(e, "title_gap"),
                width,
                desc_h * len(row["lines"]),
            ],
        )

    def landmarks(self):
        """(name, box, text) of every landmark, in the record's order; text is None where the landmark has none."""
        marks = [
            ("settings-scrim", self.scrim, None),
            ("settings-panel", self.panel, None),
            ("settings-nav", self.nav, None),
            ("settings-nav-heading", self.heading, "Settings"),
            ("settings-header", self.header, None),
            ("settings-title", self.title_box(), self.page),
            ("settings-footer", self.footer, FOOTER_TEXT),
        ]
        marks += [("settings-group-label", label["box"], None) for label in self.labels]
        marks += [("settings-row", row["box"], None) for row in self.rows]
        for row in self.rows:
            title, description = self.text_boxes(row)
            marks.append(("settings-row-title", title, None))
            marks.append(("settings-row-description", description, None))
        marks += [("settings-divider", box, None) for box in self.dividers]
        return marks


# ------------------------------------------------------------------------------------------------ drawing


class ClippedCanvas(chrome_draw.Canvas):
    """A canvas that drops the part of a drawing that lies outside it.

    A scrolled page has rows and text past the window's edge; the base canvas would fail on them, and a real window
    simply does not show them.
    """

    def composite(self, left, top, mask, colour, alpha):
        height, width = mask.shape
        first_row, first_column = max(-top, 0), max(-left, 0)
        last_row = min(height, self.height - top)
        last_column = min(width, self.width - left)
        if last_row <= first_row or last_column <= first_column:
            return
        super().composite(
            left + first_column,
            top + first_row,
            mask[first_row:last_row, first_column:last_column],
            colour,
            alpha,
        )


def draw_text(canvas, colour, left, top, text, px, weight):
    """Text whose line box starts at top: the baseline lies the font's ascender below it."""
    canvas.text(left, top + metrics(weight)[0] * px, text, weight, px, colour)


def draw_centred_text(canvas, colour, left, box, text, px, weight):
    """Text whose cap height is centred in the box, as a control's label (chrome_draw.label_baseline)."""
    baseline = chrome_draw.label_baseline(box[1] + box[3] / 2, metrics(weight)[1] * px)
    canvas.text(left, baseline, text, weight, px, colour)


def draw_page(canvas, theme, expected, settings, states, keyboard):
    """The scrim, the panel, the page's rows and controls (clipped to the body), then the title bar, the section list
    and the footer, and the font menu over all, on a canvas that holds the window."""
    s, e = settings.s, expected
    hair = 1
    border, border_alpha = theme.border
    panel, body = settings.panel, settings.body
    canvas.rect(
        settings.scrim, np.zeros(3), e["settings"]["scrim_black_alpha"]["value"]
    )
    draw_floating.shadow(canvas, e, panel)
    radius = e["settings"]["panel_radius"]["device"]
    canvas.rounded(panel, radius, theme.rgb["background"])
    # The section list takes the panel's left corners: a rounded box past its right edge, whose overhang the page
    # column's ground covers again.
    nav = settings.nav
    reach = int(math.ceil(radius))
    canvas.rounded([nav[0], nav[1], nav[2] + reach, nav[3]], radius, theme.rgb["card"])
    canvas.rect([nav[0] + nav[2], nav[1], reach, nav[3]], theme.rgb["background"])
    canvas.rect([nav[0] + nav[2] - hair, nav[1], hair, nav[3]], border, border_alpha)
    frame = canvas.array.copy()

    # The body: everything drawn here is clipped to it by putting the frame back around it afterwards.
    top, bottom = body[1], body[1] + body[3]
    muted, ink = theme.rgb["muted_foreground"], theme.rgb["foreground"]
    label_px = e["settings"]["group_label_size"]["device"]
    label_weight = e["settings"]["group_label_weight"]["value"]
    for label in settings.labels:
        if label["box"][1] < bottom and label["box"][1] + label["box"][3] > top:
            draw_text(
                canvas, muted, *label["box"][:2], label["text"], label_px, label_weight
            )
    for box in settings.dividers:
        if top <= box[1] < bottom:
            canvas.rect(box, border, border_alpha)
    title_px = e["cap_heights"]["text_title"]["size_px"] * s
    desc_px = e["cap_heights"]["text_desc"]["size_px"] * s
    pill_radius = e["controls"]["button"]["radius"]["device"]
    for row in settings.rows:
        box = row["box"]
        if box[1] >= bottom or box[1] + box[3] <= top:
            continue
        title, description = settings.text_boxes(row)
        draw_text(canvas, ink, title[0], title[1], row["row"]["label"], title_px, 500)
        for number, line in enumerate(row["lines"]):
            draw_text(
                canvas,
                muted,
                description[0],
                description[1] + number * settings.px(DESCRIPTION_LINE),
                line,
                desc_px,
                400,
            )
        if "tray" in row:
            canvas.rounded(row["tray"], pill_radius, theme.rgb["card"])
        if "stepper_value" in row:
            value_box, text = row["stepper_value"]
            px = e["controls"]["button"]["text_px"] * s
            width = chrome_draw.text_width(text, 400, px)
            draw_centred_text(
                canvas,
                ink,
                value_box[0] + (value_box[2] - width) / 2,
                value_box,
                text,
                px,
                400,
            )
    draw_controls(canvas, theme, e, settings, states, keyboard, header=False)
    outside = np.ones(canvas.array.shape[:2], dtype=bool)
    outside[top:bottom, body[0] : body[0] + body[2]] = False
    canvas.array[outside] = frame[outside]

    # The title bar, the footer and the section list's heading, which do not scroll.
    header, footer = settings.header, settings.footer
    canvas.rect(
        [header[0], header[1] + header[3] - hair, header[2] - hair, hair],
        border,
        border_alpha,
    )
    canvas.rect([footer[0], footer[1], footer[2] - hair, hair], border, border_alpha)
    heading_px = e["settings"]["nav_heading_size"]["device"]
    heading_weight = e["settings"]["heading_weight"]["value"]
    draw_text(
        canvas, ink, *settings.heading[:2], "Settings", heading_px, heading_weight
    )
    draw_centred_text(
        canvas,
        ink,
        header[0] + e["settings"]["title_inset"]["device"],
        [header[0], header[1], header[2], header[3]],
        settings.page,
        e["settings"]["title_size"]["device"],
        heading_weight,
    )
    footer_px = e["cap_heights"]["text_ui"]["size_px"] * s
    draw_centred_text(
        canvas,
        muted,
        footer[0] + e["settings"]["footer_inset"]["device"],
        footer,
        FOOTER_TEXT,
        footer_px,
        400,
    )
    draw_controls(canvas, theme, e, settings, states, keyboard, header=True)
    canvas.rounded(panel, radius, border, border_alpha, outline=hair)
    if settings.menu:
        draw_menu(canvas, theme, e, settings.menu, states, keyboard)
    return canvas


def draw_one(canvas, theme, e, control, state, keyboard):
    """One control as the chrome draws it, a list's checked row first filled with accent as a selected row is."""
    x, y, w, h = control["box"]
    s = e["scale"]
    container = canvas.array[
        y + h // 2, max(x - 1 - round_half_up(2 * s) - 2, 0)
    ].copy()
    if (
        control["kind"] in chrome_draw.ROW_KINDS
        and control["checked"]
        and state not in ("hover", "pressed")
        and not (state == "focus" and keyboard)
    ):
        canvas.rounded(
            control["box"],
            e["controls"][control["kind"]]["radius"]["device"],
            theme.rgb["accent"],
        )
    chrome_draw.draw_control(canvas, theme, e, control, state, keyboard, container)


def draw_controls(canvas, theme, e, settings, states, keyboard, header):
    s = settings.s
    for control in settings.controls:
        if control["header"] != header:
            continue
        box = control["box"]
        if not header and (
            box[1] >= settings.body[1] + settings.body[3]
            or box[1] + box[3] <= settings.body[1]
        ):
            continue
        draw_one(canvas, theme, e, control, states.get(control["id"], "rest"), keyboard)
        if control["kind"] == "field":
            px = e["controls"]["field"]["text_px"] * s
            draw_centred_text(
                canvas,
                theme.rgb["foreground"],
                box[0] + round_half_up(8 * s),
                box,
                control["field_text"],
                px,
                400,
            )


def draw_menu(canvas, theme, e, menu, states, keyboard):
    """The font menu: the popover's shadow and card, then its items."""
    draw_floating.shadow(canvas, e, menu["box"])
    draw_floating.draw_card(canvas, theme, e, menu["box"])
    for item in menu["items"]:
        draw_one(canvas, theme, e, item, states.get(item["id"], "rest"), keyboard)
