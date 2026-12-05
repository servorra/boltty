#!/usr/bin/env python3
"""Measures a Boltty binary's speed from outside, the same way for any build, on a private Xvfb display.

  speed.py BINARY [--runs 3] [--scale 1] [--keys 200] [--out FILE.json] [--fault NAME]

Five numbers per run, then the median and the spread (lowest..highest) over the runs:
  start      launch to the first drawing on screen (ms)
  memory     resident memory of every process running BINARY, 2 s after the first frame (MiB)
  idle       drawing bursts seen in 10 s with nothing happening (cursor blink and animations off)
  key p50/99 XTest key press to the end of the window's paint that puts the echoed character on screen (ms), over
             --keys keys
  cat        time for `cat` of 100 MB of mixed text to finish writing into the pane (s)

With --scene palette the window first gets two tabs and four panes (Ctrl+Shift+D, T, D) and the command palette
(Ctrl+Shift+P), and a sixth number is added: the time from that key press to the end of the paint that puts the
palette's first frame on screen (ms). Then memory and idle are measured with the palette open, the key number is the
paint of a typed letter or a Backspace in the palette, and cat runs in a pane behind it.

--scene settings is the same with Settings (Ctrl+comma) in place of the palette. Settings has no text to type into
on its opening page, so the key number is the paint of the moved focus ring after Tab or Shift+Tab: the two presses
before measuring put the ring on the first two controls, and the measured keys alternate between them.

The key and popover numbers are Boltty's own part (Marc, Y90 A, 2026-11-29): the press to the end of the paint, read
from the window's frame log (BOLTTY_FRAME_TRACE: a `draw` line at the end of each paint, a `clock` line giving the
log's zero as Unix time). The paint taken is the last one ending before the changed pixels were seen, so no paint
that could have shown the change is left out; without one the run fails. The time until the pixels reach an X client
also holds the X server's and the renderer's presenting, which on this Xvfb setup with software rendering Boltty does
not control and which moves with the machine's load; it is measured and printed beside each number (*_screen_ms) for
information and is not judged.

The pane runs a stand-in shell (SHELL points at a small program in the work folder) that echoes each key back at
the start of the line and, when told, runs cat on the text file and records how long it took. Drawing is seen
through the X DAMAGE extension on the root window; a key counts as shown when the pixels where the echo lands
have changed. The 100 MB file is made once from a fixed seed, so every run and every binary reads the same bytes.
--fault gives the window a planted fault (BOLTTY_CONTROL_FAULT; `slow-paint` makes every paint take 60 ms longer).
"""

import argparse
import hashlib
import json
import os
import random
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import boltty_config_xml as config_xml  # noqa: E402
from boltty_gate_app import render_env, start_xvfb  # noqa: E402
import xprobe  # noqa: E402
from boltty_config_xml import mark_logo_shown

# The 100 MB sample text is kept between runs in the gates' temp folder.
DATA_DIR = Path(os.environ.get('BOLTTY_GATE_TMP') or tempfile.gettempdir()) / 'boltty-g1-speed'
TEXT_FILE = DATA_DIR / 'mixed-100mb.txt'
TEXT_BYTES = 100_000_000
TEXT_SEED = 20261117
IDLE_SECONDS = 10
SCENE_CHORDS = (
    ('Control_L', 'Shift_L', 'd'),  # split right: two panes in the first tab
    ('Control_L', 'Shift_L', 't'),  # a second tab
    ('Control_L', 'Shift_L', 'd'),  # two panes in it: four in all
)
# What each scene opens, the two key combinations whose echo is timed (the first is pressed first), the key presses
# that put the screen in a state where the second one changes pixels, and the name of the opening number.
SCENES = {
    'palette': dict(
        opener=('Control_L', 'Shift_L', 'p'),
        pair=(('BackSpace',), ('a',)),
        prepare=(),
        label='palette first frame',
    ),
    'settings': dict(
        opener=('Control_L', 'comma'),
        pair=(('Shift_L', 'Tab'), ('Tab',)),
        prepare=(('Tab',),),
        label='Settings first frame',
    ),
}
SETTLE_SECONDS = 15
SCREEN = (1600, 1000)
# How much later than the screen change a paint may seem to end: the two clocks are lined up through Unix time.
CLOCK_SLACK_S = 0.001

STAND_IN_SHELL = r"""#!/usr/bin/python3 -I
import os, select, subprocess, sys, time, tty
from pathlib import Path
here = Path(__file__).resolve().parent
tty.setraw(0)
os.write(1, b'\x1b[2J\x1b[Hready\r\n')
(here / 'shell-ready').write_text('ready')
while True:
    readable, _, _ = select.select([0], [], [], 0.05)
    if readable:
        data = os.read(0, 64)
        if not data:
            break
        for byte in data:
            os.write(1, b'\r' + bytes([byte]))
    order = here / 'cat-go'
    if order.exists():
        order.unlink()
        started = time.monotonic()
        subprocess.run(['cat', str(here / 'cat-file')], check=True)
        took = time.monotonic() - started
        (here / 'cat-took').write_text(f'{took:.6f}\n')
"""


def make_text_file():
    """Writes the mixed text once: SGR colours (16, 256 and true colour), short and long lines, some CJK."""
    if TEXT_FILE.exists() and TEXT_FILE.stat().st_size == TEXT_BYTES:
        return
    DATA_DIR.mkdir(parents=True, exist_ok=True)
    rng = random.Random(TEXT_SEED)
    words = [''.join(rng.choice('abcdefghijklmnopqrstuvwxyz') for _ in range(rng.randint(1, 10))) for _ in range(500)]
    wide = [chr(c) for c in range(0x4E00, 0x4E00 + 400)]
    chunks, size = [], 0
    while size < TEXT_BYTES:
        kind = rng.random()
        if kind < 0.45:  # short line
            line = ' '.join(rng.choice(words) for _ in range(rng.randint(1, 4)))
        elif kind < 0.75:  # long line that wraps
            line = ' '.join(rng.choice(words) for _ in range(rng.randint(40, 300)))
        elif kind < 0.85:  # wide characters
            line = ''.join(rng.choice(wide) for _ in range(rng.randint(5, 60)))
        else:  # coloured words
            parts = []
            for _ in range(rng.randint(3, 20)):
                style = rng.choice(
                    [
                        f'\x1b[{rng.randint(30, 37)}m',
                        f'\x1b[1;{rng.randint(90, 97)}m',
                        f'\x1b[38;5;{rng.randint(0, 255)}m',
                        f'\x1b[38;2;{rng.randint(0, 255)};{rng.randint(0, 255)};{rng.randint(0, 255)}m',
                        f'\x1b[48;5;{rng.randint(0, 255)}m',
                    ]
                )
                parts.append(style + rng.choice(words) + '\x1b[0m')
            line = ' '.join(parts)
        data = (line + '\n').encode()
        chunks.append(data)
        size += len(data)
    blob = b''.join(chunks)[:TEXT_BYTES]
    partial = TEXT_FILE.with_suffix('.partial')
    partial.write_bytes(blob)
    partial.rename(TEXT_FILE)


def sha256(path):
    digest = hashlib.sha256()
    with path.open('rb') as handle:
        for block in iter(lambda: handle.read(1 << 20), b''):
            digest.update(block)
    return digest.hexdigest()


def until(check, label, seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        value = check()
        if value:
            return value
        time.sleep(0.01)
    raise RuntimeError(f'timed out after {seconds} s waiting for {label}')


def resident_mib(work):
    """Adds up VmRSS of the run's own processes (processes_under), the window and the session server it started."""
    total = 0
    for pid in processes_under(work):
        try:
            for line in Path(f'/proc/{pid}/status').read_text().splitlines():
                if line.startswith('VmRSS:'):
                    total += int(line.split()[1])
        except (FileNotFoundError, PermissionError, ProcessLookupError):
            continue  # the process ended while being read
    return total / 1024


def processes_under(work):
    """The processes whose command line names the run's private work folder: the window (its --config) and the
    session server it started (its --socket under the folder's runtime). Matching the binary's path instead would
    count and stop every other gate's window of the same build, and would miss these once the binary is rebuilt
    under them (their exe then reads "(deleted)"), leaving the server running."""
    folder, found = str(work), []
    for entry in Path('/proc').iterdir():
        if not entry.name.isdigit() or int(entry.name) == os.getpid():
            continue
        try:
            if folder in (entry / 'cmdline').read_bytes().replace(b'\0', b' ').decode(errors='replace'):
                found.append(int(entry.name))
        except (FileNotFoundError, PermissionError, ProcessLookupError):
            continue
    return found


def stop_pids(pids):
    for pid in pids:
        try:
            os.kill(pid, 15)
        except ProcessLookupError:
            continue
    end = time.monotonic() + 5
    while time.monotonic() < end and any(Path(f'/proc/{pid}').exists() for pid in pids):
        time.sleep(0.05)
    for pid in pids:
        if Path(f'/proc/{pid}').exists():
            try:
                os.kill(pid, 9)
            except ProcessLookupError:
                continue


def changed_box(before, after):
    rows, cols = np.nonzero(np.any(before != after, axis=2))
    if rows.size == 0:
        return None
    return int(cols.min()), int(rows.min()), int(cols.max()) + 1, int(rows.max()) + 1


class Session:
    """One Xvfb display, one window of the binary under test, with a private home."""

    def __init__(self, binary, scale, work, fault=None):
        self.binary, self.work = binary, work
        # Unix time minus the monotonic clock the XTest presses are timed on, to line the frame log up with them.
        self.clock_offset = time.time() - time.monotonic()
        for name in ('home', 'config', 'state', 'runtime'):
            (work / name).mkdir(mode=0o700)
        shell = work / 'stand-in-shell'
        shell.write_text(STAND_IN_SHELL)
        shell.chmod(0o700)
        (work / 'cat-file').symlink_to(TEXT_FILE)
        config = work / 'config.xml'
        config_xml.write(
            config,
            {
                'columns': 120,
                'rows': 36,
                'animations': False,
                'restore_layout': False,
                'osc52_read': False,
                'osc52_write': False,
                'cursor_blink': 'off',
                'tools_panel': 'off',
            },
        )
        self.xvfb, self.display = start_xvfb(f'{SCREEN[0]}x{SCREEN[1]}x24')
        self.x = xprobe.Display(self.display)
        mark_logo_shown(str(work / 'state'))
        self.env = {
            'PATH': '/usr/bin:/bin',
            'HOME': str(work / 'home'),
            'XDG_CONFIG_HOME': str(work / 'config'),
            'XDG_STATE_HOME': str(work / 'state'),
            'XDG_RUNTIME_DIR': str(work / 'runtime'),
            'DISPLAY': self.display,
            'SHELL': str(shell),
            'WINIT_UNIX_BACKEND': 'x11',
            'GPUI_X11_SCALE_FACTOR': f'{scale:g}',
            'WINIT_X11_SCALE_FACTOR': f'{scale:g}',
            'LP_NUM_THREADS': os.environ.get('LP_NUM_THREADS', '8'),
            # The window's frame log: the end of each paint, which the key and popover numbers are timed to.
            'BOLTTY_FRAME_TRACE': str(work / 'frames.csv'),
        }
        if fault:
            # The window reads planted faults only while it writes its control record.
            self.env.update(BOLTTY_CONTROL_FAULT=fault, BOLTTY_CONTROL_RECORD=str(work / 'controls.jsonl'))
        render_env(self.env)
        self.config = config
        self.app = None

    def start(self):
        """Launches the window; returns ms from launch to the first drawing on screen."""
        self.x.count_damage(0.2)  # anything Xvfb drew while starting
        launched = time.monotonic()
        self.launched_unix = time.time()
        self.app = subprocess.Popen(
            [str(self.binary), '--config', str(self.config)],
            env=self.env,
            cwd=self.work,
            stdout=subprocess.DEVNULL,
            stderr=(self.work / 'app.err').open('wb'),
        )
        seen = self._first_content(launched + 30)
        window = until(self._window_id, 'the window to be mapped', 15)
        subprocess.run(['xdotool', 'windowfocus', '--sync', window], env=self.env, check=True)
        until((self.work / 'shell-ready').exists, 'the stand-in shell', 15)
        until(lambda: self.x.wait_damage(0.5) is None, 'the window to settle', 15)
        return (seen - launched) * 1000

    def _first_content(self, deadline):
        """Time of the first drawing after which the screen holds more than the black root and one flat fill.

        Mapping a window paints its plain background long before the first real frame (54 ms against 340 ms
        for today's Boltty, by its own frame log), so a bare damage event is not a frame.
        """
        while (left := deadline - time.monotonic()) > 0:
            seen = self.x.wait_damage(left)
            if seen is None:
                break
            pixels = self.x.grab(0, 0, *SCREEN).view(np.uint32)
            if np.unique(pixels).size > 2:
                return seen
        raise RuntimeError('the window drew no content within 30 s')

    def _window_id(self):
        result = subprocess.run(
            ['xdotool', 'search', '--onlyvisible', '--pid', str(self.app.pid)],
            env=self.env,
            capture_output=True,
            text=True,
        )
        ids = result.stdout.split()
        return ids[0] if ids else None

    def paint_ends(self):
        """When each paint in the frame log ended, on the monotonic clock."""
        rows = [row for row in trace_rows(self.work) if len(row) == 3]
        clock = next((int(row[1]) for row in rows if row[0] == 'clock'), None)
        if clock is None:
            raise RuntimeError('the window writes no frame log (BOLTTY_FRAME_TRACE) with a clock line')
        return [(clock + int(row[1])) / 1e6 - self.clock_offset for row in rows if row[0] == 'draw']

    def own_ms(self, ends, pressed, seen, what):
        """ms from the press to the end of the last paint before `what` was seen on screen: Boltty's own part."""
        shown = [end for end in ends if pressed < end <= seen + CLOCK_SLACK_S]
        if not shown:
            raise RuntimeError(f'the frame log has no paint between the key press and {what} on screen')
        return (max(shown) - pressed) * 1000

    def open_scene(self, scene):
        """Two tabs and four panes, then the scene's window. Returns ms from its key press to the end of the paint of
        its first frame, and to that frame on screen."""
        for chord in SCENE_CHORDS:
            self.x.chord(*chord)
            until(lambda: self.x.wait_damage(0.5) is None, 'the layout to settle', SETTLE_SECONDS)
        self.x.count_damage(0.2)
        before = self.x.grab(0, 0, *SCREEN)
        pressed = self.x.chord(*SCENES[scene]['opener'])
        while True:
            seen = self.x.wait_damage(2)
            if seen is None:
                raise RuntimeError(f'the {scene} key drew nothing')
            if np.any(self.x.grab(0, 0, *SCREEN) != before):
                break
        until(lambda: self.x.wait_damage(0.5) is None, f'the {scene} window to settle', SETTLE_SECONDS)
        own = self.own_ms(self.paint_ends(), pressed, seen, f'the {scene} window')
        return own, (seen - pressed) * 1000

    def latency(self, keys, rng, pair=(('b',), ('a',)), prepare=()):
        """Echo latency in ms for `keys` key presses, alternating the two key combinations of `pair` so each changes
        the pixels: to the end of the paint, and to the screen. The `prepare` presses come first, so the second key of
        `pair` changes the same pixels every time."""
        for combination in prepare:
            self.x.chord(*combination)
            self.x.count_damage(0.5)
        self.x.count_damage(0.3)
        before = self.x.grab(0, 0, *SCREEN)
        self.x.chord(*pair[1])
        if self.x.wait_damage(2) is None:
            raise RuntimeError('a key press drew nothing')
        time.sleep(0.5)
        box = changed_box(before, self.x.grab(0, 0, *SCREEN))
        if box is None:
            raise RuntimeError('a key press changed no pixels')
        x0, y0, x1, y1 = box
        x0, y0 = max(0, x0 - 2), max(0, y0 - 2)
        width, height = min(SCREEN[0], x1 + 2) - x0, min(SCREEN[1], y1 + 2) - y0
        presses = []
        for index in range(keys):
            self.x.count_damage(0.03 + rng.random() * 0.05)
            previous = self.x.grab(x0, y0, width, height)
            pressed = self.x.chord(*pair[index % 2])
            while True:
                seen = self.x.wait_damage(2)
                if seen is None:
                    raise RuntimeError(f'key {index + 1} of {keys} never showed on screen')
                if np.any(self.x.grab(x0, y0, width, height) != previous):
                    presses.append((pressed, seen))
                    break
        ends = self.paint_ends()
        own = [self.own_ms(ends, pressed, seen, f'key {n + 1}') for n, (pressed, seen) in enumerate(presses)]
        return own, [(seen - pressed) * 1000 for pressed, seen in presses], box

    def cat_seconds(self):
        took = self.work / 'cat-took'
        (self.work / 'cat-go').write_text('go')
        until(took.exists, 'cat to finish', 600)
        return float(until(took.read_text, 'the cat time', 5))

    def close(self):
        pids = processes_under(self.work)
        if self.app is not None and self.app.pid not in pids and self.app.poll() is None:
            pids.append(self.app.pid)
        stop_pids(pids)
        if self.app is not None:
            self.app.wait(timeout=10)
        self.x.close()
        stop_pids([self.xvfb.pid])
        self.xvfb.wait(timeout=10)


def trace_rows(work):
    path = work / 'frames.csv'
    return [line.split(',') for line in path.read_text().splitlines()] if path.exists() else []


def trace_frames(work):
    """Frames in the binary's own frame log, or 0 when it writes none."""
    return sum(row[0] == 'frame' for row in trace_rows(work))


def trace_first_frame_ms(work, launched_unix):
    """Launch to the first frame the binary itself logged, as a cross-check; None when it logs none."""
    rows = trace_rows(work)
    clock = next((int(row[1]) for row in rows if row[0] == 'clock'), None)
    first = next((int(row[2]) for row in rows if row[0] == 'frame'), None)
    if clock is None or first is None:
        return None
    return (clock + first) / 1000 - launched_unix * 1000


def percentile(values, share):
    ordered = sorted(values)
    return ordered[min(len(ordered) - 1, round(share * (len(ordered) - 1)))]


def one_run(binary, scale, keys, seed, scene, fault=None):
    with tempfile.TemporaryDirectory(prefix='speed-', dir=DATA_DIR) as folder:
        session = Session(binary, scale, Path(folder), fault)
        try:
            start_ms = session.start()
            time.sleep(2)
            popover_ms, popover_screen_ms = session.open_scene(scene) if scene else (None, None)
            time.sleep(2 if scene else 0)
            memory = resident_mib(session.work)
            idle_from = trace_frames(session.work)
            idle = session.x.count_damage(IDLE_SECONDS)
            idle_trace = trace_frames(session.work) - idle_from
            timed = SCENES[scene] if scene else dict(pair=(('b',), ('a',)), prepare=())
            samples, on_screen, box = session.latency(keys, random.Random(seed), timed['pair'], timed['prepare'])
            cat = session.cat_seconds()
            trace_start = trace_first_frame_ms(session.work, session.launched_unix)
        finally:
            session.close()
    return {
        'popover_ms': popover_ms,
        'popover_screen_ms': popover_screen_ms,
        'start_ms': start_ms,
        'memory_mib': memory,
        'idle_draws': idle,
        'key_p50_ms': statistics.median(samples),
        'key_p99_ms': percentile(samples, 0.99),
        'key_screen_p50_ms': statistics.median(on_screen),
        'key_screen_p99_ms': percentile(on_screen, 0.99),
        'cat_s': cat,
        'echo_box': box,
        'keys': len(samples),
        'trace_start_ms': trace_start,
        'trace_idle_frames': idle_trace,
    }


NUMBERS = [
    ('start_ms', 'start to first frame', 'ms', 1),
    ('memory_mib', 'memory after start', 'MiB', 1),
    ('idle_draws', 'drawing in 10 s idle', 'bursts', 0),
    ('key_p50_ms', 'key to paint end p50', 'ms', 2),
    ('key_p99_ms', 'key to paint end p99', 'ms', 2),
    ('key_screen_p50_ms', 'on screen p50 (info)', 'ms', 2),
    ('key_screen_p99_ms', 'on screen p99 (info)', 'ms', 2),
    ('cat_s', 'cat 100 MB', 's', 2),
]


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    parser.add_argument('binary', type=Path)
    parser.add_argument('--runs', type=int, default=3)
    parser.add_argument('--scale', type=float, default=1.0)
    parser.add_argument('--keys', type=int, default=200)
    parser.add_argument('--out', type=Path)
    parser.add_argument(
        '--scene', choices=sorted(SCENES), help='open two tabs, four panes and the palette or the Settings window first'
    )
    parser.add_argument('--fault', help='a planted window fault (BOLTTY_CONTROL_FAULT), to prove a check fails')
    args = parser.parse_args()
    numbers = NUMBERS
    if args.scene:
        label = SCENES[args.scene]['label']
        numbers = NUMBERS + [
            ('popover_ms', f'{label}, painted', 'ms', 1),
            ('popover_screen_ms', f'{label}, on screen (info)', 'ms', 1),
        ]
    if not os.access(args.binary, os.X_OK):
        parser.error(f'{args.binary} is not an executable file')
    if args.runs < 1 or args.keys < 2:
        parser.error('--runs must be at least 1 and --keys at least 2')
    make_text_file()
    print(f'text file {TEXT_FILE}: {TEXT_FILE.stat().st_size} bytes, sha256 {sha256(TEXT_FILE)[:16]}')
    version = subprocess.run([str(args.binary), '--version'], capture_output=True, text=True).stdout.strip()
    print(f'binary {args.binary} ({version}), scale {args.scale:g}, {args.runs} runs, {args.keys} keys each')
    runs = []
    for number in range(args.runs):
        result = one_run(args.binary, args.scale, args.keys, TEXT_SEED + number, args.scene, args.fault)
        runs.append(result)
        print(f'run {number + 1}: ' + ', '.join(f'{key} {result[key]:.{digits}f}' for key, _, _, digits in numbers))
        if result['trace_start_ms'] is not None:
            print(
                f'       its own frame log: first frame {result["trace_start_ms"]:.1f} ms after launch, '
                f'{result["trace_idle_frames"]} frames while idle'
            )
    print(f'{"number":<24}{"median":>10}{"spread":>22}')
    summary = {}
    for key, label, unit, digits in numbers:
        values = [run[key] for run in runs]
        summary[key] = {'median': statistics.median(values), 'low': min(values), 'high': max(values)}
        spread = f'{min(values):.{digits}f}..{max(values):.{digits}f}'
        print(f'{label:<24}{statistics.median(values):>10.{digits}f}{spread:>16} {unit}')
    if args.out:
        args.out.write_text(
            json.dumps(
                {
                    'binary': str(args.binary),
                    'version': version,
                    'scale': args.scale,
                    'scene': args.scene,
                    'runs': runs,
                    'summary': summary,
                },
                indent=2,
            )
            + '\n'
        )
    return 0


if __name__ == '__main__':
    try:
        sys.exit(main())
    except RuntimeError as error:
        print(f'speed: {error}', file=sys.stderr)
        sys.exit(1)
