"""Which Boltty the gate harnesses drive, and the environment every one of them must use.

BOLTTY_BIN names the window binary to drive instead of the one in the build folder. The session server
(boltty-server) and the commands (boltty-cli) are the programs beside it, as an installed Boltty finds them. A gate
that leaves a check out for the window says so in its output.

isolated_env() is the environment for any window or server a gate starts: no variable that reaches the user's
desktop session (a Wayland display, the D-Bus session bus) and nothing that looks like a credential.
"""

import atexit
import json
import os
import select
import shutil
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

DESKTOP = ('WAYLAND_DISPLAY', 'DBUS_SESSION_BUS_ADDRESS', 'XDG_SESSION_TYPE')
CREDENTIAL_WORDS = ('KEY', 'TOKEN', 'SECRET', 'PASSWORD', 'PASSWD')


def pin_binaries(paths, folder):
    """Copies each binary in `paths` (the window, a probe) into `folder` and returns the copies' absolute paths, in
    order. A fault proof runs these copies, so a build of the shared target/ folder during the proof cannot change
    which binary a run tests. Prints each copy's source and build time (the source's modification time) on stderr,
    for the proof's log. A copy keeps the source's file name, so two sources must not share one."""
    folder = Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    copies = []
    sources = [Path(source) for source in paths]
    for source in sources:
        built = time.strftime('%Y-%m-%d %H:%M:%S', time.localtime(source.stat().st_mtime))
        copy = (folder / source.name).resolve()
        if copy.exists():
            raise RuntimeError(f'{copy} already exists: two binaries named {source.name}?')
        shutil.copy2(source, copy)
        print(f'pinned: {source} built {built} -> {copy}', file=sys.stderr, flush=True)
        copies.append(copy)
        # A window finds its server and the commands beside itself, so they are copied with it.
        for name in ('boltty-server', 'boltty-cli'):
            sibling = source.with_name(name)
            if source.name == 'boltty' and sibling.is_file() and not (folder / name).exists():
                shutil.copy2(sibling, folder / name)
    return copies


def override():
    """The window binary from BOLTTY_BIN, or None for the one in the build folder."""
    value = os.environ.get('BOLTTY_BIN')
    if not value:
        return None
    path = Path(value)
    if not (path.is_file() and os.access(path, os.X_OK)):
        raise RuntimeError(f'BOLTTY_BIN={value} is not an executable file')
    return path


_RENDER_SAID = False


def render_env(env):
    """Sets the Vulkan driver in a child's environment `env` (a dict, changed in place and returned): the lavapipe ICD
    file BOLTTY_LAVAPIPE_ICD names, or else the system's default drivers (no VK_DRIVER_FILES or VK_ICD_FILENAMES). The
    first call in a process prints which on stderr, "render: lavapipe PATH" or "render: default Vulkan drivers", as
    scripts/gate-render-env.sh does for the shell gates."""
    global _RENDER_SAID
    icd = os.environ.get('BOLTTY_LAVAPIPE_ICD')
    env.pop('VK_DRIVER_FILES', None)
    env.pop('VK_ICD_FILENAMES', None)
    if icd:
        if not Path(icd).is_file():
            raise RuntimeError(f'BOLTTY_LAVAPIPE_ICD names no file: {icd}')
        env['VK_DRIVER_FILES'] = icd
    if not _RENDER_SAID:
        print(f'render: lavapipe {icd}' if icd else 'render: default Vulkan drivers', file=sys.stderr, flush=True)
        _RENDER_SAID = True
    # The side tabs' cache check (gate_lag.py L5): with BOLTTY_CACHE_CHECK in the gate's own environment every window
    # also builds its cached views fresh each frame and records a `stale-cache` line on any difference.
    if os.environ.get('BOLTTY_CACHE_CHECK'):
        env['BOLTTY_CACHE_CHECK'] = os.environ['BOLTTY_CACHE_CHECK']
    return env


def abstract_x_displays():
    """Display numbers whose X server listens on the abstract socket @/tmp/.X11-unix/XN. A server started in another
    /tmp (a sandboxed session) has no lock or socket file in ours, but X clients connect to the abstract socket
    first, so a second server on that number would get its clients and they would fail to connect."""
    found = set()
    for line in Path('/proc/net/unix').read_text().splitlines()[1:]:
        name = line.split()[-1]
        if name.startswith('@/tmp/.X11-unix/X') and name[17:].isdigit():
            found.add(int(name[17:]))
    return found


# Private displays from :300 up, clear of every desktop display and its lower test ranges.
DISPLAY_FIRST, DISPLAY_LAST = 300, 399
XVFB_READY_SECONDS = 20


def display_free(number, abstract):
    """Whether no X server seems to use display `number`: no lock file, no socket file (also not Xwayland's `XN_`),
    and no abstract socket (`abstract`, from abstract_x_displays()). Never :0 to :99: the user's desktop lives there
    (Xvfb once took :0 from Marc's Xwayland and cut new X11 apps off his desktop, 2026-11-13)."""
    return number not in abstract and not any(
        os.path.lexists(path)
        for path in (f'/tmp/.X{number}-lock', f'/tmp/.X11-unix/X{number}', f'/tmp/.X11-unix/X{number}_'))


def start_xvfb(screen, *extra):
    """Starts a private Xvfb with one screen of `screen` (WxHxD) and returns (its process, its DISPLAY, ':N').

    Safe when several gates start displays at once. A free-looking number is only a guess: another gate may pick
    the same one before either Xvfb runs. Started with -displayfd, the X server writes no lock file; it claims the
    number by binding the abstract socket @/tmp/.X11-unix/X<N>, which fails while another server holds it, and it
    reports the number on -displayfd only once it listens. So a number counts as ours only when our Xvfb reports
    it; an Xvfb that lost the number exits without reporting, and the next number is tried.

    Before it is returned, the display gets a key for every keysym in TYPED_KEYSYMS (bind_typed_keysyms); when that
    fails, the Xvfb is stopped and HarnessError raised. The Xvfb runs with -noreset: without it, the server resets
    whenever its last client leaves (right after the binding, and again whenever a gate restarts its window), and
    a reset puts the default keymap back."""
    for number in range(DISPLAY_FIRST, DISPLAY_LAST + 1):
        if not display_free(number, abstract_x_displays()):
            continue
        read_end, write_end = os.pipe()
        process = subprocess.Popen(
            ['Xvfb', f':{number}', '-displayfd', str(write_end), '-screen', '0', screen, '-nolisten', 'tcp',
             '-noreset', *extra],
            pass_fds=(write_end,), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        os.close(write_end)
        reply = _read_reply(read_end)
        os.close(read_end)
        if reply == str(number):
            try:
                match_randr_mode(f':{number}', screen)
                bind_typed_keysyms(f':{number}')
            except HarnessError:
                process.terminate()
                process.wait(timeout=10)
                raise
            return process, f':{number}'
        if process.poll() is None:
            process.terminate()
        process.wait(timeout=10)
    raise RuntimeError(f'no X display between :{DISPLAY_FIRST} and :{DISPLAY_LAST} could be started')


def match_randr_mode(display, screen):
    """Sets Xvfb's RandR output mode to match `screen` (WxHxD).

    Recent Xvfb builds create Screen 0 at the requested size while leaving the RandR output `screen` on its default
    1280x1024 mode, which clamps pointer motion (xdotool) to 0..1279 x 0..1023. When xrandr reports a connected output
    whose active mode differs from WxH, this adds and selects a WxH mode on it.
    """
    parts = screen.split('x')
    if len(parts) < 2 or not (parts[0].isdigit() and parts[1].isdigit()):
        return
    width, height = int(parts[0]), int(parts[1])
    if width <= 0 or height <= 0 or not shutil.which('xrandr'):
        return
    env = dict(os.environ, DISPLAY=display)
    query = subprocess.run(['xrandr', '--query'], env=env, capture_output=True, text=True, check=False)
    if query.returncode != 0:
        return
    output = None
    want = f'{width}x{height}'
    has_mode = False
    for line in query.stdout.splitlines():
        words = line.split()
        if len(words) >= 2 and words[1] == 'connected':
            output = words[0]
            if any(word.startswith(f'{want}+') for word in words[2:]):
                return
        elif output and words and words[0] == want:
            has_mode = True
    if not output:
        return
    if not has_mode:
        newmode = subprocess.run(
            ['xrandr', '--newmode', want, '0', str(width), str(width), str(width), str(width),
             str(height), str(height), str(height), str(height)],
            env=env, capture_output=True, text=True, check=False)
        if newmode.returncode != 0:
            raise HarnessError(f'HARNESS: xrandr --newmode {want} on {display} failed: {newmode.stderr.strip()[-300:]}')
        addmode = subprocess.run(
            ['xrandr', '--addmode', output, want],
            env=env, capture_output=True, text=True, check=False)
        if addmode.returncode != 0:
            raise HarnessError(
                f'HARNESS: xrandr --addmode {output} {want} on {display} failed: {addmode.stderr.strip()[-300:]}')
    apply = subprocess.run(
        ['xrandr', '--output', output, '--mode', want],
        env=env, capture_output=True, text=True, check=False)
    if apply.returncode != 0:
        raise HarnessError(
            f'HARNESS: xrandr --output {output} --mode {want} on {display} failed: {apply.stderr.strip()[-300:]}')


class HarnessError(RuntimeError):
    """The harness could not set up the display: a gate reports it as a harness fault, never as a product result."""


# Keysyms the window gates type or press with xdotool that Xvfb's default keymap has no key for. xdotool sends such
# a keysym by binding it to a spare keycode, pressing the key and unbinding it about 12 ms later. The window fetches
# the keymap from the X server only when it handles the mapping event, so a window busy for longer than that sees
# the key after the unbinding, as no symbol at all, and the character is lost (flake CA2/CK1, a lost β). With each
# keysym on a key of its own from the start, xdotool never rebinds anything. A gate that types another character
# outside ASCII adds its keysym here.
TYPED_KEYSYMS = (
    'Greek_beta',  # β: gate_compose_box.py's T, typed into the compose box
    'eacute',  # é: gate_tab_names.py's N3, a name of 70 é typed into the rename field
    'dead_acute',  # gate_pane.py's W5, the dead key that starts marked text in the editor
)


def _keymap(display):
    """xmodmap -pke on `display`: each keycode's line, keycode -> the keysym names after its `=`."""
    reply = subprocess.run(['xmodmap', '-pke'], env=dict(os.environ, DISPLAY=display), capture_output=True,
                           text=True, check=False)
    if reply.returncode != 0:
        raise HarnessError(f'HARNESS: xmodmap -pke on {display} failed: {reply.stderr.strip()[-300:]}')
    keymap = {}
    for line in reply.stdout.splitlines():
        head, _, syms = line.partition('=')
        words = head.split()
        if len(words) == 2 and words[0] == 'keycode' and words[1].isdigit():
            keymap[int(words[1])] = syms.split()
    return keymap


def bind_typed_keysyms(display):
    """Puts every keysym in TYPED_KEYSYMS that `display` has no key for on a spare keycode of its own (the highest
    ones with no keysym, so xdotool still finds the low spare ones for anything else), then reads the keymap back.
    Raises HarnessError when xmodmap is missing or fails, or when a keysym still has no key afterwards."""
    if not shutil.which('xmodmap'):
        raise HarnessError('HARNESS: xmodmap is missing (package xorg-xmodmap); the gates bind typed keysyms with it')
    keymap = _keymap(display)
    bound = {sym for syms in keymap.values() for sym in syms}
    wanted = [sym for sym in TYPED_KEYSYMS if sym not in bound]
    spare = sorted((code for code, syms in keymap.items() if not syms), reverse=True)
    if len(spare) < len(wanted):
        raise HarnessError(f'HARNESS: {display} has {len(spare)} spare keycodes for {len(wanted)} keysyms')
    if wanted:
        expressions = [part for code, sym in zip(spare[:len(wanted)], wanted, strict=True) for part in ('-e', f'keycode {code} = {sym}')]
        reply = subprocess.run(['xmodmap', *expressions], env=dict(os.environ, DISPLAY=display),
                               capture_output=True, text=True, check=False)
        if reply.returncode != 0 or reply.stderr.strip():
            raise HarnessError(f'HARNESS: xmodmap could not bind {wanted} on {display}: {reply.stderr.strip()[-300:]}')
    bound = {sym for syms in _keymap(display).values() for sym in syms}
    missing = [sym for sym in TYPED_KEYSYMS if sym not in bound]
    if missing:
        raise HarnessError(f'HARNESS: keysyms {missing} have no key on {display} after binding them')


def _read_reply(read_end):
    """What Xvfb wrote on its -displayfd, up to its line end: '' when it exited or stayed silent too long."""
    reply, deadline = b'', time.monotonic() + XVFB_READY_SECONDS
    while not reply.endswith(b'\n'):
        left = deadline - time.monotonic()
        if left <= 0 or not select.select([read_end], [], [], left)[0]:
            return ''
        chunk = os.read(read_end, 32)
        if not chunk:  # every writer closed: Xvfb exited without claiming the number
            return ''
        reply += chunk
    return reply.decode().strip()


# ---------------------------------------------------------------- the window harnesses' cleanup on every exit

# Windows not yet closed.
_OPEN_WINDOWS = []


def clean_up_on_exit(window):
    """Has `window` closed however the gate ends, short of SIGKILL. SIGTERM and SIGHUP (a timeout, a closed
    terminal) leave by SystemExit, as Ctrl+C leaves by KeyboardInterrupt, so `finally` blocks run; a window still
    open as Python exits is closed then. A gate's own signal handler stays. The window's close() ends with
    closed(window)."""
    _exit_on_stop_signals()
    _OPEN_WINDOWS.append(window)


def closed(window):
    """Takes `window` off the list of windows to close at exit. With BOLTTY_GATE_STALE_LOG set (gate_lag.py L5), the
    window's `stale-cache` record lines are appended to that file first, one JSON line each."""
    if window in _OPEN_WINDOWS:
        _OPEN_WINDOWS.remove(window)
    log = os.environ.get('BOLTTY_GATE_STALE_LOG')
    if log and hasattr(window, 'records'):
        try:
            stale = [line for line in window.records() if line.get('record') == 'stale-cache']
        except (OSError, ValueError):
            stale = []
        if stale:
            gate = Path(sys.argv[0]).name
            with open(log, 'a', encoding='utf-8') as stream:
                stream.writelines(json.dumps({'gate': gate, **line}) + '\n' for line in stale)


def _close_open_windows():
    for window in list(_OPEN_WINDOWS):
        window.close()


atexit.register(_close_open_windows)


def _exit_on_stop_signals():
    if threading.current_thread() is not threading.main_thread():
        return
    for number in (signal.SIGTERM, signal.SIGHUP):
        if signal.getsignal(number) == signal.SIG_DFL:
            signal.signal(number, lambda received, _frame: sys.exit(128 + received))


def window_servers(sock):
    """The session servers on a window's own socket `sock`. A server runs in a session of its own, so it outlives
    the window and a signal to the gate's process group, and a start that failed before `hello` never learned its
    pid. Only a command line naming this window's private socket counts."""
    name = os.fsencode(sock)
    found = []
    for entry in Path('/proc').iterdir():
        if entry.name.isdigit():
            try:
                argv = (entry / 'cmdline').read_bytes().split(b'\0')
            except OSError:
                continue
            if b'--server' in argv and name in argv:
                found.append(int(entry.name))
    return found


def stop_processes(pids):
    """Sends SIGTERM to each of `pids` still running."""
    for pid in pids:
        try:
            os.kill(pid, signal.SIGTERM)
        except ProcessLookupError:
            pass


def window_binary(bins):
    return override() or Path(bins) / 'boltty'


def server_binary(app):
    """The session server beside the window `app`."""
    return Path(app).with_name('boltty-server')


def cli_binary(app):
    """The commands' program beside the window `app`."""
    return Path(app).with_name('boltty-cli')


def server_argv(bins, socket):
    return [str(server_binary(window_binary(bins))), '--server', '--socket', str(socket)]


def agent_gate(bins):
    """The owner test client: BOLTTY_AGENT_GATE when set, else the one in the build folder."""
    return Path(os.environ.get('BOLTTY_AGENT_GATE') or Path(bins) / 'boltty-agent-gate')


def isolated_env(base=None):
    env = dict(os.environ if base is None else base)
    for key in list(env):
        if key in DESKTOP or any(word in key.upper() for word in CREDENTIAL_WORDS):
            env.pop(key)
    return env


def gpui_cell(family, size_pt, height_scale, scale=1.0):
    """boltty's terminal cell in device px for a config's font, worked out from the font file (fc-match), never
    from the binary: the width is the advance of 'm', not rounded (boltty places columns at its multiples), and
    the height is the line height round(size x height_scale x scale), the size being points x 4/3 (the config's
    font_size_pt rule)."""
    import subprocess
    from fontTools.ttLib import TTFont
    # A font Boltty bundles is read from its own file: fc-match would name whatever the system has under that name
    # (on the build machine a patched Nerd Font), or another family altogether when the name is not installed.
    bundled = {'JetBrains Mono': 'JetBrainsMono-Regular.ttf', 'Geist Mono': 'GeistMono-Regular.ttf'}
    if family in bundled:
        path = str(Path(__file__).resolve().parents[1] / 'assets/fonts' / bundled[family])
    else:
        path = subprocess.run(['fc-match', '-f', '%{file}', family], capture_output=True, text=True,
                              check=True).stdout
    font = TTFont(path)
    size = size_pt * 4 / 3
    advance = font['hmtx'][font.getBestCmap()[ord('m')]][0] / font['head'].unitsPerEm
    return advance * size * scale, round(size * height_scale * scale)


# Error output of the windows and servers a gate starts, kept in its scratch folder instead of /dev/null, so a window
# that exits early names its cause.
WINDOW_LOGS = []


def window_log(path):
    """An open file for a started window's or server's error output; print_window_errors shows its end."""
    WINDOW_LOGS.append(Path(path))
    return open(path, 'ab')  # closed by the caller with the process, or by the interpreter at exit


def print_window_errors(lines=20):
    """Prints the last LINES lines of every kept error output that has any, as note lines, before a gate's FAIL."""
    for path in WINDOW_LOGS:
        if path.exists() and path.stat().st_size:
            for line in path.read_text(errors='replace').splitlines()[-lines:]:
                print(f'note: window error ({path.parent.name}/{path.name}): {line}', flush=True)
