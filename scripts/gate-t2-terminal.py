#!/usr/bin/env python3
"""T2 gate: the terminal feels like Ptyxis (Marc, 2026-11-12: "the same look and feel as Ptyxis").

Usage: gate-t2-terminal.py [--fault scale|blink|colors|keys|bold]
The bold fault prints F2's bold line without SGR 1.
A fault changes the run's input on purpose; the gate must then FAIL.

Everything runs in a real Boltty window on a private Xvfb display at scale 1, with software Vulkan.

Interface fixed by this gate (config keys the work must accept):
  font_family "JetBrains Mono" (bundled with Boltty), font_size_pt 11,
  cell_height_scale 1.25 (default 1.0), cell_width_scale (default 1.0),
  cursor_blink "system" (default) | "on" | "off", cursor_blink_time_ms (default 1200),
  cursor_blink_timeout_s (default 10). "system" follows GNOME's org.gnome.desktop.interface cursor-blink,
  cursor-blink-time and cursor-blink-timeout when readable, else on / 1200 / 10.
  terminal_colors {"background","foreground","cursor","ansi":[16]}: overrides the terminal's colours only;
  the rest of the window keeps the theme.
  `boltty terminal-colors import FILE.palette` prints the [Dark] section of a Ptyxis palette as that JSON object
  (keys background, foreground, cursor, ansi = Color0..Color15, lowercase #rrggbb). Checked as I1.

Expected results, fixed before the work from independent sources:
  K1 TERM in a pane is xterm-256color.
  K2 bytes a program receives per key, from `infocmp -1 xterm-256color` and xterm's ctlseqs (normal cursor mode
     for arrows/Home/End; application mode after DECCKM ESC[?1h): see KEYS_NORMAL, KEYS_APP, KEYS_BOTH below.
  K3 Midnight Commander (/usr/bin/mc -u): F9 then Down opens the menu bar's Left menu ("Listing format" on screen;
     the same keys in tmux 3.x show it, checked 2026-11-12); after
     Escape Escape and F10 it exits and the shell prompt shows no stray "[A"/"[B"/"[C"/"[D".
  C1 terminal_colors from Marc's Ptyxis palette "riley": cell backgrounds for SGR 41-47 are exactly the palette's
     Color1-Color7 (each channel within 2), the empty pane background is #151a23, and the sidebar keeps the
     theme's own sidebar colour (terminal colours are independent).
  C2 theme stone-light, no terminal_colors: SGR 41-46 cells are exactly stone-light's ansi[1..6] (within 2).
     Boltty 1.2.2 drew colours brighter (theme red #f0716a shown as #f8b2ac), so this fails before the fix.
  F1 JetBrains Mono 11 pt with cell_height_scale 1.25: 14 cells are 126 px wide (within 2) and one cell row is
     25 px tall (within 1). The rule is the one measured from Ptyxis 50.1 / VTE 0.84.1 with IBM Plex Mono at that
     size and scale (9 x 26 px cells, /tmp/ref/ptyxis-run/ptyxis.png): the advance of 'm' (8.8 px for
     both fonts) to whole pixels, 9, and floor(natural height x 1.25), the natural height being ceil(hhea ascent) +
     ceil(-hhea descent) at 14.67 px: 21 for Plex (26 px rows), 20 for JetBrains Mono's file (1020 / -300 per 1000),
     so 25. JetBrains Mono, which Boltty bundles, replaced IBM Plex Mono on 2026-11-26: Plex is not installed on the
     build machine, so the windows fell back to another face and the cell checks measured that one.
  F2 bold (SGR 1) text has at least 1.3 times the ink pixels of the same text in regular (Ptyxis measured 1.57).
     Ink: over 72 px by one row from the grid's left edge, the pixels whose red + green + blue is more than 150 above
     the background's, in two rows of "MMMMMMMM" in C1's riley colours. boltty is held to gpui's own counts
     instead, 493 in regular and 612 in bold, each within 2 %. They come from a reference program with none of
     boltty's drawing code (2026-11-29, gpui-ce revision b327731): it loads the bundled
     JetBrainsMono-Regular.ttf and -Bold.ttf, sets grey text rendering as the window does (gpui's default, colour
     sub-pixels, gives 527 and 622), and draws both lines with shape_line at 11 x 4/3 px on 18 px rows, ligatures
     off, #d6d2c4 on #151a23, on the same private X display and Vulkan driver. Starting on a whole pixel, where the
     window's grid starts, it gave 493 and 612, and its two lines matched the window's pixel for pixel. Starting a
     quarter, half and three quarters of a pixel further on it gave 470/628, 490/634 and 475/606 (bold 1.24 to 1.34
     times regular, so 1.3 is out of reach where the grid starts); with the bold line in the regular face, bold
     equalled regular every time. A change of the font files, the gpui-ce revision or the text rendering mode needs
     new counts from such a program.
  B1 default config (cursor_blink "system", no GNOME settings readable in the test): after one key press the
     window draws at least 14 frames in the next 10 s (a 600 ms half-cycle gives 16-17) and 0 frames from
     11 s to 16 s, and the cursor cell shows the cursor colour at the end (blinking stops with it visible).
  B2 cursor_blink "off": 0 frames from 1 s to 6 s after a key press.
  G1 surface format on Marc's desktop. `vulkaninfo` on his Hyprland session with the RX 7900 XT (RADV) lists, in
     this order: R16G16B16A16_SFLOAT, R16G16B16A16_UNORM, A2R10G10B10_UNORM, A2B10G10R10_UNORM, B8G8R8A8_SRGB,
     B8G8R8A8_UNORM, R8G8B8A8_SRGB, R8G8B8A8_UNORM, R5G6B5_UNORM (sRGB non-linear colour space). Boltty 1.2.2
     takes the first non-sRGB one, the float format, which Hyprland shows as linear light: every colour is drawn
     brighter (Graphite sidebar #080808 shown #323232, card #111111 shown #494949, Ink red #f0716a shown #f8b2ac in
     Marc's screenshots). The lib test `cargo test -p boltty-render surface_format_hyprland_radv` must exist, feed
     that list in that order to the window's real format choice, and expect Bgra8Unorm.

With BOLTTY_BIN (boltty) the window's checks run. F1's cell there comes from the bundled font file, since its
line height is the font size x cell_height_scale: 'm' advances 600 of 1000 units, so at 11 pt (11 x 4/3 = 14.67 px)
14 cells are 14 x 8.8 = 123.2 px wide, and one row is round(14.67 x 1.25) = 18 px tall. Left out, and listed in the
output: I1 (a command of today's boltty, not the window) and the surface format lib test (today's renderer).
"""
import os, re, shutil, socket, json, subprocess, sys, tempfile, time
from pathlib import Path
import importlib.util as _config_xml_util
_config_xml_spec = _config_xml_util.spec_from_file_location('boltty_config_xml', Path(__file__).with_name('boltty_config_xml.py'))
config_xml = _config_xml_util.module_from_spec(_config_xml_spec)
_config_xml_spec.loader.exec_module(config_xml)  # config.xml writer and reader shared by the gate harnesses
_app_spec = _config_xml_util.spec_from_file_location('boltty_gate_app', Path(__file__).with_name('boltty_gate_app.py'))
gate_app = _config_xml_util.module_from_spec(_app_spec)
_app_spec.loader.exec_module(gate_app)  # which window binary to drive (BOLTTY_BIN)

TARGET = Path(os.environ['CARGO_TARGET_DIR'])
APP = gate_app.window_binary(TARGET / 'debug')
GPUI = gate_app.override() is not None
# F1's cell: today's window rounds the advance and scales the font's natural height (see F1 above); boltty's is
# worked out from the bundled font file.
CELL_W, CELL_H = gate_app.gpui_cell('JetBrains Mono', 11, 1.25) if GPUI else (9, 25)
GPUI_INK = (493, 612)  # F2 on boltty: the regular and the bold line, from the reference program F2 describes
FAULT = sys.argv[2] if len(sys.argv) > 2 and sys.argv[1] == '--fault' else None
# The run's work folder: $BOLTTY_T2_WORK, else a new one of its own (gate_work.py), never a fixed one two runs share.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from gate_work import work_folder  # noqa: E402
from boltty_config_xml import mark_logo_shown
ROOT = work_folder('BOLTTY_T2_WORK', 't2')
RILEY = {'background': '#151a23', 'foreground': '#d6d2c4', 'cursor': '#f0ece0',
         'ansi': ['#151a23', '#e5776a', '#9fc184', '#e3c169', '#7fa7d8', '#bf98d9', '#68bfb5', '#d6d2c4',
                  '#5d687c', '#f29488', '#b8d6a0', '#f0d48c', '#a0c0e8', '#d4b3ea', '#8ad4cb', '#f0ece0']}
RILEY_PALETTE_FILE = '[Palette]\nName=Riley (mission-control)\nPrimary=false\n\n[Dark]\nBackground=#151a23\nForeground=#d6d2c4\nCursor=#f0ece0\nTitlebarBackground=#10141b\nTitlebarForeground=#d6d2c4\nColor0=#151a23\nColor1=#e5776a\nColor2=#9fc184\nColor3=#e3c169\nColor4=#7fa7d8\nColor5=#bf98d9\nColor6=#68bfb5\nColor7=#d6d2c4\nColor8=#5d687c\nColor9=#f29488\nColor10=#b8d6a0\nColor11=#f0d48c\nColor12=#a0c0e8\nColor13=#d4b3ea\nColor14=#8ad4cb\nColor15=#f0ece0\n\n[Light]\nBackground=#151a23\nForeground=#d6d2c4\nCursor=#f0ece0\nTitlebarBackground=#10141b\nTitlebarForeground=#d6d2c4\nColor0=#151a23\nColor1=#e5776a\nColor2=#9fc184\nColor3=#e3c169\nColor4=#7fa7d8\nColor5=#bf98d9\nColor6=#68bfb5\nColor7=#d6d2c4\nColor8=#5d687c\nColor9=#f29488\nColor10=#b8d6a0\nColor11=#f0d48c\nColor12=#a0c0e8\nColor13=#d4b3ea\nColor14=#8ad4cb\nColor15=#f0ece0\n'  # Marc's Ptyxis palette, copied 2026-11-12
STONE_LIGHT_ANSI = json.loads(Path(__file__).resolve().parents[1].joinpath('assets/themes/stone-light.json').read_text())['ansi']
E = '\x1b'
KEYS_NORMAL = [('Up', E + '[A'), ('Down', E + '[B'), ('Right', E + '[C'), ('Left', E + '[D'),
               ('Home', E + '[H'), ('End', E + '[F')]
KEYS_APP = [('Up', E + 'OA'), ('Down', E + 'OB'), ('Right', E + 'OC'), ('Left', E + 'OD'),
            ('Home', E + 'OH'), ('End', E + 'OF')]
KEYS_BOTH = [('F1', E + 'OP'), ('F2', E + 'OQ'), ('F3', E + 'OR'), ('F4', E + 'OS'), ('F5', E + '[15~'),
             ('F6', E + '[17~'), ('F7', E + '[18~'), ('F8', E + '[19~'), ('F9', E + '[20~'), ('F10', E + '[21~'),
             ('F12', E + '[24~'), ('Insert', E + '[2~'), ('Delete', E + '[3~'), ('Prior', E + '[5~'),
             ('Next', E + '[6~'), ('shift+Up', E + '[1;2A'), ('ctrl+Right', E + '[1;5C'), ('alt+x', E + 'x'),
             ('BackSpace', '\x7f'), ('Tab', '\t'), ('shift+Tab', E + '[Z'), ('Escape', E)]
# Reads keys raw and logs each read() as JSON, one line per read. Optional argv[2] "app" sets DECCKM first.
LOGGER = r'''
import json, os, sys, termios, tty, select
out = open(sys.argv[1], "a")
fd = sys.stdin.fileno(); old = termios.tcgetattr(fd); tty.setraw(fd)
if len(sys.argv) > 2 and sys.argv[2] == "app": os.write(1, b"\x1b[?1h")
os.write(1, b"LOGGER-READY\r\n")
try:
    while True:
        r, _, _ = select.select([fd], [], [], 30)
        if not r: break
        data = os.read(fd, 64)
        if data == b"q": break
        out.write(json.dumps(data.decode("latin-1")) + "\n"); out.flush()
finally:
    os.write(1, b"\x1b[?1l"); termios.tcsetattr(fd, termios.TCSADRAIN, old)
'''


class Fail(Exception):
    pass



def require(ok, label):
    if not ok:
        raise Fail(label)


def until(fn, label, timeout=15):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        v = fn()
        if v:
            return v
        time.sleep(.1)
    raise Fail(label)


class Conn:
    def __init__(self, path):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.settimeout(30)
        self.s.connect(str(path))
        self.r = self.s.makefile('rb')
        self.seq = 0

    def call(self, v, op, **args):
        self.seq += 1
        self.s.sendall((json.dumps(dict(v=v, id=str(self.seq), op=op, **args)) + '\n').encode())
        reply = json.loads(self.r.readline(4 << 20))
        require(reply.get('ok') is True, f'RPC {op}: {reply.get("error")}')
        return reply['result']


# The Xvfb screen of each window's private display; a gate that needs a wider window sets this first.
SCREEN = '1600x1000x24'


class Window:
    """One private Xvfb display with one Boltty window; close() stops both and the window's server."""

    def __init__(self, name, **cfg):
        self.w = ROOT / name
        self.w.mkdir(mode=0o700)
        for d in ('home', 'config', 'data', 'state', 'runtime'):
            (self.w / d).mkdir(mode=0o700)
        self.procs, self.server, self.errors = [], None, None
        gate_app.clean_up_on_exit(self)
        try:
            self._start(cfg)
        except BaseException:
            # A window that fails to start must not leave its display running.
            self.close()
            raise

    def _start(self, cfg):
        env = {k: v for k, v in os.environ.items()
               if not k.startswith(('XDG_', 'BOLTTY', 'WAYLAND', 'DBUS', 'GNOME', 'GSETTINGS'))}
        mark_logo_shown(str(self.w / 'state'))
        env.update(HOME=str(self.w / 'home'), XDG_CONFIG_HOME=str(self.w / 'config'), XDG_DATA_HOME=str(self.w / 'data'),
                   XDG_STATE_HOME=str(self.w / 'state'), XDG_RUNTIME_DIR=str(self.w / 'runtime'), SHELL='/bin/sh',
                   GSETTINGS_BACKEND='memory', WINIT_UNIX_BACKEND='x11', WINIT_X11_SCALE_FACTOR='1', GPUI_X11_SCALE_FACTOR='1', LP_NUM_THREADS=os.environ.get('LP_NUM_THREADS', '8'),
                   BOLTTY_FRAME_TRACE=str(self.w / 'frames.csv'))
        gate_app.render_env(env)
        config = self.w / 'config.xml'
        # One pane (also the default since 2026-11-25, written out so the window never depends on it): every check
        # on this window is about one pane, and a second startup pane would take the keys from the first.
        config_xml.write(config, dict(dict(restore_layout=False, history=False, rails=True,
                                           new_window_panes=1), **cfg))
        x, env['DISPLAY'] = gate_app.start_xvfb(SCREEN)
        self.procs.append(x)
        self.env = env
        self.sock = self.w / 'window.sock'
        self.errors = gate_app.window_log(self.w / 'window.err')
        p = subprocess.Popen([str(APP), '--socket', str(self.sock), '--config', str(config)], env=env, cwd=str(self.w),
                             stdout=subprocess.DEVNULL, stderr=self.errors)
        self.procs.append(p)
        until(lambda: self.sock.exists() or require(p.poll() is None, 'window startup'), 'window socket', 40)
        self.wid = until(lambda: (subprocess.run(['xdotool', 'search', '--pid', str(p.pid)], env=env,
                                                 capture_output=True, text=True).stdout.split() or [None])[0], 'window', 40)
        self.x('windowsize', '--sync', self.wid, '1400', '900')
        self.x('windowmove', '--sync', self.wid, '0', '0')
        self.o = Conn(self.sock)
        self.o.call(3, 'auth', token=Path(str(self.sock) + '.owner').read_text().strip())
        self.server = self.o.call(3, 'hello').get('server_pid')
        self.tab = until(lambda: next(iter(t['tab_id'] for t in self.o.call(1, 'list_tabs')['tabs']), None), 'first pane')
        time.sleep(2)
        self.x('windowfocus', '--sync', self.wid)
        self.x('mousemove', '--window', self.wid, '700', '450', 'click', '1')
        time.sleep(.5)

    def x(self, *args):
        subprocess.run(['xdotool', *args], env=self.env, check=True, stdout=subprocess.DEVNULL)

    def type(self, text):
        self.x('type', '--delay', '25', text)

    def key(self, *keys):
        for k in keys:
            self.x('key', k)
            time.sleep(.3)

    def screen(self):
        s = self.o.call(4, 'screen', tab_id=self.tab, history_offset=0, history_limit=64)
        lines = s.get('history', {}).get('lines', []) + s.get('lines', [])
        return '\n'.join(l if isinstance(l, str) else l.get('text', '') for l in lines)

    def shot(self, name):
        path = self.w / f'{name}.png'
        subprocess.run(['ffmpeg', '-loglevel', 'error', '-y', '-f', 'x11grab', '-video_size', '1400x900', '-i',
                        self.env['DISPLAY'] + '+0,0', '-frames:v', '1', str(path)], env=self.env, check=True,
                       stdin=subprocess.DEVNULL)
        from PIL import Image
        return Image.open(path).convert('RGB')

    def frames(self):
        f = self.w / 'frames.csv'
        lines = f.read_text().splitlines() if f.exists() else []
        clock = next((int(l.split(',')[1]) for l in lines if l.startswith('clock,')), 0)
        # Today's window writes "phases,TIME,..."; boltty writes "frame,0,TIME" (its trace's event lines).
        return [(clock + int(l.split(',')[1 if l.startswith('phases,') else 2])) / 1e6
                for l in lines if l.startswith(('phases,', 'frame,'))]

    def close(self):
        if self.server:
            gate_app.stop_processes([self.server])
        for p in reversed(self.procs):
            if p.poll() is None:
                p.terminate()
                try:
                    p.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    p.kill()
                    p.wait()
        # Last, with the window gone, so none starts after the look. Every window's socket is window.sock in self.w.
        gate_app.stop_processes(gate_app.window_servers(self.w / 'window.sock'))
        # A second close signals nothing: by then a stopped process's ID may be another's.
        self.server = None
        # Subclasses with their own start (gate-q1-look's Win) keep their error file themselves.
        errors = getattr(self, 'errors', None)
        if errors:
            errors.close()
        gate_app.closed(self)


def rgb(h):
    return tuple(int(h[i:i + 2], 16) for i in (1, 3, 5))


def near(a, b, tol=2):
    return all(abs(x - y) <= tol for x, y in zip(a, b))


def find_run(im, colour, y_range=None):
    """First pixel of `colour` (within 2) scanning rows top to bottom; returns (x, y) or None."""
    W, H = im.size
    want = rgb(colour)
    for y in (y_range or range(H)):
        for x in range(W):
            if near(im.getpixel((x, y)), want):
                return x, y
    return None


def keys_story(win):
    win.type('echo TERM=$TERM\n')
    until(lambda: 'TERM=xterm-256color' in win.screen(), 'K1 TERM is xterm-256color')
    logger = win.w / 'logger.py'
    logger.write_text(LOGGER)
    for mode, table in (('normal', KEYS_NORMAL + KEYS_BOTH), ('app', KEYS_APP + KEYS_BOTH)):
        log = win.w / f'keys-{mode}.log'
        arg = '' if (mode == 'normal' or FAULT == 'keys') else ' app'
        win.type(f'clear; python3 {logger} {log}{arg}\n')
        until(lambda: 'LOGGER-READY' in win.screen(), f'K2 key logger started ({mode})')
        for name, _ in table:
            win.key(name)
        win.type('q')
        time.sleep(1)
        got = [json.loads(l) for l in log.read_text().splitlines()] if log.exists() else []
        want = [seq for _, seq in table]
        bad = [f'{name}: got {got[i]!r}' if i < len(got) else f'{name}: nothing'
               for i, (name, seq) in enumerate(table) if i >= len(got) or got[i] != seq]
        require(not bad and len(got) == len(want), f'K2 key bytes ({mode}): ' + '; '.join(bad[:6]))
    win.type('clear; /usr/bin/mc -u\n')
    until(lambda: 'Name' in win.screen() and 'Size' in win.screen(), 'K3 mc started', 20)
    time.sleep(1)
    win.key('F9', 'Down')
    until(lambda: 'Listing format' in win.screen(), 'K3 F9 then Down opens the mc Left menu', 8)
    win.key('Escape', 'Escape')
    time.sleep(1)
    win.key('F10')
    until(lambda: 'Name' not in win.screen(), 'K3 F10 quits mc', 8)
    win.type('echo MC-DONE\n')
    until(lambda: 'MC-DONE' in win.screen(), 'K3 shell back')
    require(not re.search(r'\[[ABCD]\b', win.screen().split('MC-DONE')[0][-200:]), 'K3 no stray arrow text')


def palette_line():
    blocks = ''.join(f'\\033[{40 + i}m  ' for i in range(1, 8)) + '\\033[0m'
    bold = '' if FAULT == 'bold' else '\\033[1m'
    return f"clear; printf 'MMMMMMMM\\n{bold}MMMMMMMM\\033[0m\\n{blocks}\\n'; sleep 30\n"


def colours_and_font(win, ansi, label, check_font, check_independent=None):
    win.type(palette_line())
    time.sleep(2)
    im = win.shot(label)
    # Both windows have their tab or title bar above y 60.
    start = find_run(im, ansi[1], range(60, 800))
    require(start, f'C {label}: red cell colour {ansi[1]} found on screen')
    x0, y0 = start
    W, H = im.size
    row = [im.getpixel((x, y0 + 3)) for x in range(x0, min(W, x0 + 400))]
    for i in range(1, 7):
        require(any(near(p, rgb(ansi[i])) for p in row), f'C {label}: SGR {40 + i} cell is {ansi[i]}')
    if check_independent:
        bg, sidebar = check_independent
        require(near(im.getpixel((x0 + 700, y0 + 200)), rgb(bg)), f'C {label}: empty pane background is {bg}')
        require(not near(im.getpixel((20, 600)), rgb(bg)), f'C {label}: sidebar keeps the theme colour')
    if not check_font:
        return
    x_end = x0
    while x_end + 1 < W and any(near(im.getpixel((x_end + 1, y0 + 3)), rgb(ansi[i])) for i in range(1, 8)):
        x_end += 1
    width = x_end - x0 + 1
    require(abs(width - 14 * CELL_W) <= 2, f'F1 14 cells are {14 * CELL_W:g} px wide (observed {width})')
    y_end = y0
    while y_end + 1 < H and near(im.getpixel((x0 + 2, y_end + 1)), rgb(ansi[1])):
        y_end += 1
    height = y_end - y0 + 1
    require(abs(height - CELL_H) <= 1, f'F1 one cell row is {CELL_H} px tall (observed {height})')
    bgc = im.getpixel((x0 + 700, y0 + 200))

    def ink(y):
        return sum(1 for yy in range(y, y + height) for xx in range(x0, x0 + 72)
                   if sum(im.getpixel((xx, yy))) > sum(bgc) + 150)
    regular, bold = ink(y0 - 2 * height), ink(y0 - height)
    if GPUI:
        for face, count, want in zip(('regular', 'bold'), (regular, bold), GPUI_INK):
            require(abs(count - want) <= .02 * want,
                    f"F2 the {face} line has gpui's own {want} ink pixels within 2 % (observed {count}; regular "
                    f'{regular}, bold {bold})')
    else:
        require(regular > 0 and bold >= 1.3 * regular, f'F2 bold has 1.3x the ink of regular ({bold} vs {regular})')


def blink(win, mode):
    win.type('clear\n')
    time.sleep(13)  # let any blink from startup typing time out
    t0 = time.time()
    win.key('space')
    time.sleep(16.5)
    f = win.frames()
    early = [t for t in f if t0 + .3 <= t <= t0 + 10]
    late = [t for t in f if t0 + 11 <= t <= t0 + 16]
    if mode == 'off':
        require(not [t for t in f if t0 + 1 <= t <= t0 + 6], 'B2 blink off: no frames 1-6 s after a key')
        return
    require(len(early) >= 14, f'B1 cursor blinks for 10 s after a key ({len(early)} frames)')
    require(not late, f'B1 blinking stops after 10 s ({len(late)} frames from 11 to 16 s)')


def main():
    shutil.rmtree(ROOT, ignore_errors=True)
    ROOT.mkdir(parents=True, mode=0o700)
    riley = json.loads(json.dumps(RILEY))
    if FAULT == 'colors':
        riley['ansi'][1] = '#000000'
    scale = 1.0 if FAULT == 'scale' else 1.25
    stories = [
        ('keys', dict(theme='dark', theme_dark='ink'), keys_story),
        ('riley', dict(theme='dark', theme_dark='stone-dark', font_family='JetBrains Mono', font_size_pt=11,
                       cell_height_scale=scale, terminal_colors=riley, cursor_blink='off'),
         lambda w: colours_and_font(w, RILEY['ansi'], 'riley', True, (RILEY['background'], None))),
        ('light', dict(theme='light', theme_light='stone-light', cursor_blink='off'),
         lambda w: colours_and_font(w, STONE_LIGHT_ANSI, 'light', False)),
        ('blink-default', dict(theme='dark', **({'cursor_blink': 'off'} if FAULT == 'blink' else {})),
         lambda w: blink(w, 'default')),
        ('blink-off', dict(theme='dark', cursor_blink='off'), lambda w: blink(w, 'off')),
    ]
    if FAULT == 'keys':
        stories = stories[:1]
    if GPUI:
        print('note: boltty: left out I1 (`terminal-colors import` is a command of today\'s boltty) and the '
              'surface format lib test (today\'s renderer)')
    try:
        if FAULT is None and not GPUI:
            pal = ROOT / 'riley.palette'
            pal.write_text(RILEY_PALETTE_FILE)
            r = subprocess.run([str(Path(APP).with_name('boltty-cli')), 'terminal-colors', 'import', str(pal)], capture_output=True, text=True, timeout=30)
            require(r.returncode == 0, 'I1 terminal-colors import exit code')
            try:
                got = json.loads(r.stdout)
            except ValueError:
                got = None
            require(got == RILEY, 'I1 imported Ptyxis palette equals the [Dark] section')
            print('ok: import')
        for name, cfg, story in stories:
            win = Window(name, **cfg)
            try:
                story(win)
            finally:
                win.close()
            print(f'ok: {name}')
    except Fail as e:
        gate_app.print_window_errors()
        print(f'FAIL: T2 {e}')
        return 1
    except Exception as e:  # a crash still reports FAIL, never PASS
        gate_app.print_window_errors()
        print(f'FAIL: T2 unexpected {type(e).__name__}: {e}')
        return 1
    if FAULT is None and not GPUI:
        r = subprocess.run(['cargo', 'test', '-q', '--offline', '-j', '8', '-p', 'boltty-render', '--lib',
                            'surface_format_hyprland_radv'], capture_output=True, text=True, timeout=1800)
        m = re.search(r'test result: ok\. (\d+) passed', r.stdout)
        if not (r.returncode == 0 and m and int(m.group(1)) >= 1):
            print('FAIL: T2 G1 surface_format_hyprland_radv test exists and passes')
            return 1
        print('ok: surface format')
        shutil.rmtree(ROOT, ignore_errors=True)
    print('PASS: T2 terminal')
    return 0


if __name__ == '__main__':
    sys.exit(main())
