#!/usr/bin/env python3
"""Write and read Boltty's config.xml for the gate harnesses (format of docs/config.md, Boltty 1.7).

One root <boltty version="1">, one element per setting, text values:
  booleans true | false; numbers in decimal; strings as text (XML-escaped);
  tools            <tools><tool>files</tool><tool>agents</tool></tools>
  colors           <colors><accent>#3a7bd5</accent></colors>           (one element per colour token)
  terminal_colors  <terminal_colors><background>#..</background><foreground>#..</foreground><cursor>#..</cursor>
                   <selection>#..</selection>
                   <ansi><color>#..</color> x 16, in order 0..15</ansi></terminal_colors>
  agents           <agents><agent><name>Claude Code</name><command>claude</command></agent>...</agents>
The legacy keys font_size_pt and rails are written as plain elements, as older gates pass them.

dump(dict) -> text, write(path, dict) (which adds the AI features choice, see with_ai_choice), loads(text) -> dict, load(path) -> dict (empty dict when the file is missing
or not well-formed, as the harnesses' saved() did for config.json). loads() gives the same Python values json.loads
gave for the old config.json: booleans as bool, integers as int, other numbers as float.
"""
import xml.etree.ElementTree as ET
from pathlib import Path
from xml.sax.saxutils import escape

BOOL = {'post_ai', 'compose_spell_check', 'compose_send_enter', 'osc52_write', 'osc52_read', 'restore_layout',
        'animations', 'rails', 'history', 'ask_before_closing'}
INT = {'columns', 'rows', 'notify_after_seconds', 'history_days', 'history_output_kib', 'cursor_blink_time_ms',
       'cursor_blink_timeout_s'}
NUM = {'font_size', 'font_size_pt', 'opacity', 'cell_width_scale', 'cell_height_scale'}
TERMINAL_COLOR_KEYS = ('background', 'foreground', 'cursor', 'selection')


def _scalar(value):
    if isinstance(value, bool):
        return 'true' if value else 'false'
    if isinstance(value, float):
        return repr(value)
    return escape(str(value))


def dump(cfg):
    out = ['<?xml version="1.0" encoding="UTF-8"?>', '<boltty version="1">']
    for key, value in cfg.items():
        if key == 'tools':
            out.append('  <tools>' + ''.join(f'<tool>{escape(t)}</tool>' for t in value) + '</tools>')
        elif key == 'colors':
            out.append('  <colors>' + ''.join(f'<{k}>{escape(v)}</{k}>' for k, v in value.items()) + '</colors>')
        elif key == 'terminal_colors':
            inner = ''.join(f'<{k}>{escape(value[k])}</{k}>' for k in TERMINAL_COLOR_KEYS if k in value)
            if 'ansi' in value:
                inner += '<ansi>' + ''.join(f'<color>{escape(c)}</color>' for c in value['ansi']) + '</ansi>'
            out.append(f'  <terminal_colors>{inner}</terminal_colors>')
        elif key == 'agents':
            out.append('  <agents>' + ''.join(f'<agent><name>{escape(a["name"])}</name><command>{escape(a["command"])}'
                                              f'</command></agent>' for a in value) + '</agents>')
        elif isinstance(value, (list, dict)):
            raise ValueError(f'no XML form for {key}')
        else:
            out.append(f'  <{key}>{_scalar(value)}</{key}>')
    out.append('</boltty>')
    return '\n'.join(out) + '\n'


def with_ai_choice(cfg):
    """`cfg` with the AI features choice made, unless it makes one itself: post_ai false (AI on). A config without
    post_ai (or ai_features_asked) shows a first-start card that holds the keyboard (Marc, 2026-11-29: AI features on
    by default, the card says so and offers to turn them off), so every gate's window gets an explicit choice;
    scripts/settings/gate_ai_first_start.py passes ask_ai=True to see the card."""
    if 'post_ai' in cfg or 'ai_features_asked' in cfg:
        return cfg
    return {**cfg, 'post_ai': False}


def mark_logo_shown(state_home):
    """Writes the first-start logo's marker ($XDG_STATE_HOME/boltty/first-start-logo) into a gate's own state folder,
    as the window writes it once it has shown the logo, so a gate's window is not a new install's first start and
    shows no logo in its first tab. The marker is state, not a setting: no config key, no changed Settings row, and a
    build from before the logo never looks at it. scripts/logo/gate_logo.py starts without it to see the first start.
    Folders it makes are private (0700), as the window wants its state folder."""
    home = Path(state_home)
    home.mkdir(parents=True, exist_ok=True, mode=0o700)
    folder = home / "boltty"
    folder.mkdir(exist_ok=True, mode=0o700)
    (folder / "first-start-logo").write_text("shown\n", encoding="utf-8")


def write(path, cfg, ask_ai=False):
    Path(path).write_text(dump(cfg if ask_ai else with_ai_choice(cfg)))


def _number(text):
    text = text.strip()
    try:
        return int(text)
    except ValueError:
        return float(text)


def element_value(el):
    """The Python value of one setting element, as json.loads gave it from config.json."""
    key, text = el.tag, (el.text or '').strip()
    if key == 'tools':
        return [(t.text or '').strip() for t in el]
    if key == 'colors':
        return {c.tag: (c.text or '').strip() for c in el}
    if key == 'terminal_colors':
        out = {}
        for c in el:
            if c.tag == 'ansi':
                out['ansi'] = [(a.text or '').strip() for a in c]
            else:
                out[c.tag] = (c.text or '').strip()
        return out
    if key == 'agents':
        return [{f.tag: (f.text or '').strip() for f in a} for a in el]
    if key in BOOL:
        return {'true': True, 'false': False}.get(text, text)
    if key in INT or key in NUM:
        try:
            return _number(text)
        except ValueError:
            return text
    return text


def loads(text):
    root = ET.fromstring(text)
    if root.tag != 'boltty':
        raise ValueError(f'root element is <{root.tag}>, not <boltty>')
    return {el.tag: element_value(el) for el in root}


def load(path):
    try:
        return loads(Path(path).read_text())
    except (OSError, ValueError, ET.ParseError):
        return {}
