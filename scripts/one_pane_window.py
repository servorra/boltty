"""The one-pane check of a new window (BOLTTY_BIN, such as boltty-gui), run by check-one-pane.sh: a private
server, home and state; real X11 input; the window's own frame log.

  first frame   the window logs a drawn frame within 15 s of being started
  idle          0 frames in the 2 s after it settles (cursor blink and animations off)
  key           xdotool's x reaches the pane's program as exactly the byte 'x', and the window draws its echo
  pixels        (with pixels=True) the X server's pixels inside the window hold more than one colour
  unseen change (unseen_change) a pane whose folder is a quiet git repository with one commit and one untracked
                file of 3 lines, the tools panel off: once the window has drawn and read the repository's change count
                (BOLTTY_CHANGES_LOG names a read) and 1 s has passed, the untracked file is renamed, its content
                unchanged. The count's totals (1 file, 3 lines added) stay the same while its outcome (the file's
                name) changes, so nothing on screen changes: 0 frames in the 3 s after the rename, and the window
                reads the repository again within those 3 s (reads come at most every 2 s; with none, the check
                cannot judge and fails as such). The planted fault redraw-unseen-change (BOLTTY_CONTROL_FAULT, a
                boltty-gui built with control-faults) draws for any new outcome, so it gives at least 1 frame. The
                window reads its faults only while its control record is on, so this part names one
                (BOLTTY_CONTROL_RECORD). The frame trace, control record, logs and settings live outside the
                repository, so writing them changes no count.

The New tab button is left out: that window has none yet.
"""

import json
import select
import subprocess
import sys
import time
import importlib.util
from pathlib import Path
from boltty_config_xml import mark_logo_shown


def _load(name):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(f'{name}.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


config_xml = _load('boltty_config_xml')
app = _load('boltty_gate_app')

READER = ("import os,tty\ntty.setraw(0)\nos.write(1,b'READY\\r\\n')\nopen('reader-ready','w').close()\n"
          "b=os.read(0,1)\nopen('received','wb').write(b)\nos.write(1,b'ECHO:'+b+b'\\r\\n')\n"
          "while not os.path.exists('release'):\n import time; time.sleep(.05)\n")


class Failure(Exception):
    pass


def require(ok, label):
    if not ok:
        raise Failure(label)


def until(fn, label, seconds=15):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        value = fn()
        if value:
            return value
        time.sleep(.01)
    raise Failure(label)


def stop(process):
    if process.poll() is None:
        process.terminate()
    try:
        process.wait(timeout=4)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=4)


def frames(trace):
    if not trace.exists():
        return 0
    return sum(line.startswith('frame,') for line in trace.read_text().splitlines())


def changes_reads(log):
    """The change-count reads BOLTTY_CHANGES_LOG names, each "<top folder> <unix ms>": their times in ms."""
    if not log.exists():
        return []
    return [int(line.split()[-1]) for line in log.read_text().splitlines() if line.split()[-1:] and line.split()[-1].isdigit()]


def unseen_change(work, bins):
    """The unseen-change idle part (see the module's notes); returns a one-line summary or raises Failure."""
    env = app.isolated_env()
    env.pop('BOLTTY_FRAME_TRACE', None)
    for name in ('home', 'config', 'state', 'runtime', 'data', 'cache'):
        (work / name).mkdir(mode=0o700)
    mark_logo_shown(str(work / 'state'))
    env.update(HOME=str(work / 'home'), XDG_CONFIG_HOME=str(work / 'config'), XDG_STATE_HOME=str(work / 'state'),
               XDG_RUNTIME_DIR=str(work / 'runtime'), XDG_DATA_HOME=str(work / 'data'),
               XDG_CACHE_HOME=str(work / 'cache'), SHELL='/bin/sh')
    require(env.get('DISPLAY'), 'a private X display (run under xvfb-run)')
    repo = work / 'repo'
    repo.mkdir()
    git = ['git', '-C', str(repo), '-c', 'user.name=gate', '-c', 'user.email=gate@invalid', '-c', 'core.hooksPath=/dev/null']
    subprocess.run([*git, 'init', '-q', '-b', 'main'], check=True, env=env)
    (repo / 'base.txt').write_text('base\n')
    subprocess.run([*git, 'add', 'base.txt'], check=True, env=env)
    subprocess.run([*git, 'commit', '-q', '-m', 'start'], check=True, env=env)
    (repo / 'notes.txt').write_text('one\ntwo\nthree\n')
    (work / 'config' / 'boltty').mkdir(parents=True, exist_ok=True)
    config_xml.write(work / 'config' / 'boltty' / 'config.xml', {})
    config = work / 'config.xml'
    config_xml.write(config, dict(columns=124, rows=37, theme='dark', restore_layout=False, animations=False,
                                  cursor_blink='off', osc52_write=False, osc52_read=False, tools_panel='off'))
    socket, trace, reads = work / 'server.sock', work / 'frames.csv', work / 'changes.log'
    children, logs = [], []

    def launch(argv, child_env, label, pipe=False, cwd=work):
        log = (work / f'{label}.log').open('wb')
        logs.append(log)
        process = subprocess.Popen([str(x) for x in argv], env=child_env, cwd=cwd, stderr=log,
                                   stdin=subprocess.PIPE if pipe else subprocess.DEVNULL,
                                   stdout=subprocess.PIPE if pipe else subprocess.DEVNULL)
        children.append(process)
        return process

    try:
        launch(app.server_argv(bins, socket), env, 'server')
        until(socket.exists, 'private server startup')
        owner = launch([app.agent_gate(bins), 'owner', socket], env, 'owner', pipe=True)

        def call(op, args=None):
            owner.stdin.write(json.dumps(dict(v=1, op=op, args=args or {})).encode() + b'\n')
            owner.stdin.flush()
            require(select.select([owner.stdout], [], [], 15)[0], f'owner reply to {op}')
            reply = json.loads(owner.stdout.readline())
            require(reply.get('ok'), f'owner RPC {op}')
            return reply['result']

        tab = call('open_tab', dict(rows=24, cols=80, allow_agent=False))['tab_id']
        # A quiet program whose folder is the repository: it prints nothing, so only the count could draw.
        call('run', dict(tab_id=tab, argv=[sys.executable, '-c', 'import time\nwhile True: time.sleep(1)'],
                         cwd=str(repo)))
        window = launch([app.window_binary(bins), '--socket', socket, '--config', config],
                        dict(env, BOLTTY_FRAME_TRACE=str(trace), BOLTTY_CHANGES_LOG=str(reads),
                             BOLTTY_CONTROL_RECORD=str(work / 'controls.jsonl')), 'window')
        until(lambda: frames(trace) > 0 or (window.poll() is not None and require(False, 'window startup')),
              'first frame', 15)
        until(lambda: changes_reads(reads), 'unseen change: the window reads the repository\'s count', 15)
        time.sleep(1)
        before_frames, rename_ms = frames(trace), int(time.time() * 1000)
        (repo / 'notes.txt').rename(repo / 'renamed.txt')
        time.sleep(3)
        drawn = frames(trace) - before_frames
        later = [ms for ms in changes_reads(reads) if ms > rename_ms]
        require(later, 'unseen change: no count read in the 3 s after the rename, so the check cannot judge')
        require(drawn == 0, f'unseen change: expected 0 frames in the 3 s after the rename, observed {drawn}')
        call('close_tab', dict(tab_id=tab))
        return f'0 frames after an unseen change ({len(later)} count read(s) after the rename)'
    finally:
        for process in reversed(children):
            stop(process)
        for log in logs:
            log.close()


def check(work, bins, pixels=False):
    """Runs the pane part; returns a one-line summary or raises Failure."""
    env = app.isolated_env()
    env.pop('BOLTTY_FRAME_TRACE', None)
    for name in ('home', 'config', 'state', 'runtime', 'data', 'cache'):
        (work / name).mkdir(mode=0o700)
    mark_logo_shown(str(work / 'state'))
    env.update(HOME=str(work / 'home'), XDG_CONFIG_HOME=str(work / 'config'), XDG_STATE_HOME=str(work / 'state'),
               XDG_RUNTIME_DIR=str(work / 'runtime'), XDG_DATA_HOME=str(work / 'data'),
               XDG_CACHE_HOME=str(work / 'cache'), SHELL='/bin/sh')
    require(env.get('DISPLAY'), 'a private X display (run under xvfb-run)')
    config = work / 'config.xml'
    # The session server reads its own settings file: give it the AI features choice too (Y93 C, AI on).
    (work / 'config' / 'boltty').mkdir(parents=True, exist_ok=True)
    config_xml.write(work / 'config' / 'boltty' / 'config.xml', {})
    config_xml.write(config, dict(columns=124, rows=37, theme='dark', restore_layout=False, animations=False,
                                  cursor_blink='off', osc52_write=False, osc52_read=False))
    (work / 'reader.py').write_text(READER)
    socket = work / 'server.sock'
    trace = work / 'frames.csv'
    children, logs = [], []

    def launch(argv, child_env, label, pipe=False):
        log = (work / f'{label}.log').open('wb')
        logs.append(log)
        process = subprocess.Popen([str(x) for x in argv], env=child_env, cwd=work, stderr=log,
                                   stdin=subprocess.PIPE if pipe else subprocess.DEVNULL,
                                   stdout=subprocess.PIPE if pipe else subprocess.DEVNULL)
        children.append(process)
        return process

    def xdo(*args):
        result = subprocess.run(['xdotool', *map(str, args)], env=env, stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, timeout=10)
        require(result.returncode == 0, f'X11 input command {args[0]}')
        return result.stdout.decode().strip()

    try:
        launch(app.server_argv(bins, socket), env, 'server')
        until(socket.exists, 'private server startup')
        owner = launch([app.agent_gate(bins), 'owner', socket], env, 'owner', pipe=True)

        def call(op, args=None):
            owner.stdin.write(json.dumps(dict(v=1, op=op, args=args or {})).encode() + b'\n')
            owner.stdin.flush()
            require(select.select([owner.stdout], [], [], 15)[0], f'owner reply to {op}')
            reply = json.loads(owner.stdout.readline())
            require(reply.get('ok'), f'owner RPC {op}')
            return reply['result']

        tab = call('open_tab', dict(rows=24, cols=80, allow_agent=False))['tab_id']
        call('run', dict(tab_id=tab, argv=[sys.executable, str(work / 'reader.py')], cwd=str(work)))
        until((work / 'reader-ready').exists, 'the pane program started')
        started = time.monotonic()
        window = launch([app.window_binary(bins), '--socket', socket, '--config', config],
                        dict(env, BOLTTY_FRAME_TRACE=str(trace)), 'window')
        until(lambda: frames(trace) > 0 or (window.poll() is not None and require(False, 'window startup')),
              'first frame', 15)
        first_ms = (time.monotonic() - started) * 1000
        wid = until(lambda: (xdo('search', '--onlyvisible', '--pid', window.pid).split() or [None])[0], 'window id')
        xdo('windowfocus', '--sync', wid)
        time.sleep(.5)
        before = frames(trace)
        time.sleep(2)
        idle = frames(trace) - before
        require(idle == 0, f'idle: expected 0 frames in 2 s, observed {idle}')
        colours = None
        if pixels:
            from PIL import ImageGrab
            geometry = xdo('getwindowgeometry', '--shell', wid)
            g = dict(line.split('=') for line in geometry.splitlines())
            x, y, w, h = (int(g[k]) for k in ('X', 'Y', 'WIDTH', 'HEIGHT'))
            image = ImageGrab.grab(bbox=(x, y, x + w, y + h), xdisplay=env['DISPLAY'])
            colours = len(image.getcolors(1 << 24) or [])
            require(colours > 1, f'pixels: the window shows {colours} colour(s)')
        before = frames(trace)
        xdo('key', '--window', wid, 'x')
        until(lambda: (work / 'received').exists() and (work / 'received').read_bytes(), 'key reaches the pane')
        require((work / 'received').read_bytes() == b'x', 'the exact key byte x')
        until(lambda: frames(trace) > before, 'the echo is drawn', 5)
        (work / 'release').write_text('')
        call('close_tab', dict(tab_id=tab))
        summary = f'first frame {first_ms:.0f} ms, 0 idle frames, key x reached the pane and was drawn'
        return summary + (f', {colours} colours on screen' if pixels else '')
    finally:
        for process in reversed(children):
            stop(process)
        for log in logs:
            log.close()
