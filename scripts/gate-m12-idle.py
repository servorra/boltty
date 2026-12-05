#!/usr/bin/env python3
"""Private-display real-window idle and one-key echo frame check.

The reader program writes the key it reads to a file named 'received' in the pane's folder. With the tools panel
on (the default) the Files tool lists that folder and re-reads it on the 1 s poll, so it shows 'received' and
redraws exactly once (Q1 gate F1: a file created from outside appears in the tree). So the key costs its echo
frames (1..2, the M12 design) plus one Files frame within the next second:
  tools_panel "off": 0 idle frames in 2 s; 1..2 frames in the 2 s after the key.
  default (Files shown): 0 idle frames in 2 s; 2..3 frames in the 2 s after the key (echo + the Files tree).
The key is the first one after the pointer, so gpui-ce redraws the window whole for it (the change from pointer to
keyboard input), which with the echo makes two frames.

So that nothing else on screen changes while the frames are counted:
  - the reader runs on the alternate screen, where a program waiting for input does not ask for the user, so its
    tab's state stays the same before and after it reads the key;
  - tabs are not grouped by project: the work folder lies in a git checkout, and with grouping the Files tool would
    list the checkout's top, where the new file does not show;
  - the idle count starts 4 s after the window has the keyboard, once its first once-a-second looks have drawn.
"""
import json
import os
from pathlib import Path
import importlib.util as _config_xml_util
_config_xml_spec = _config_xml_util.spec_from_file_location('boltty_config_xml', Path(__file__).with_name('boltty_config_xml.py'))
config_xml = _config_xml_util.module_from_spec(_config_xml_spec)
_config_xml_spec.loader.exec_module(config_xml)  # config.xml writer and reader shared by the gate harnesses
_app_spec = _config_xml_util.spec_from_file_location('boltty_gate_app', Path(__file__).with_name('boltty_gate_app.py'))
app = _config_xml_util.module_from_spec(_app_spec)
_app_spec.loader.exec_module(app)  # which window binary to drive (BOLTTY_BIN) and the isolated environment
import select
import subprocess
import sys
import tempfile
import time


def require(ok, label):
    if not ok:
        raise RuntimeError(label)


def until(fn, label, seconds=15):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        value = fn()
        if value:
            return value
        time.sleep(.02)
    raise RuntimeError(label)


def stop(p):
    if p.poll() is None:
        p.terminate()
    try: p.wait(timeout=5)
    except subprocess.TimeoutExpired: p.kill(); p.wait(timeout=5)


def run(extra):
    target = Path(os.environ['CARGO_TARGET_DIR'])
    bins = target / 'debug'
    with tempfile.TemporaryDirectory(prefix='m12-idle-', dir=target) as tmp:
        work = Path(tmp)
        env = app.isolated_env()
        for directory in ('home','config','state','runtime','data','cache'): (work / directory).mkdir(mode=0o700)
        config_xml.mark_logo_shown(str(work/'state'))
        trace = work / 'frames.csv'
        env.update(HOME=str(work/'home'), XDG_CONFIG_HOME=str(work/'config'), XDG_STATE_HOME=str(work/'state'),
                   XDG_RUNTIME_DIR=str(work/'runtime'), XDG_DATA_HOME=str(work/'data'), XDG_CACHE_HOME=str(work/'cache'), SHELL='/bin/sh', WINIT_UNIX_BACKEND='x11', BOLTTY_FRAME_TRACE=str(trace))
        config=work/'config.xml'
        config_xml.write(config,{'animations':False,'restore_layout':False,'osc52_read':False,'osc52_write':False,'cursor_blink':'off','tab_groups':'none',**extra})
        reader=work/'reader.py'
        reader.write_text("import os,tty,time\ntty.setraw(0)\nos.write(1,b'\\x1b[?1049hREADY\\r\\n')\nb=os.read(0,1)\nopen('received','wb').write(b)\nos.write(1,b'ECHO:'+b+b'\\r\\n')\nwhile not os.path.exists('release'): time.sleep(.05)\n")
        sock=work/'server.sock'; children=[]; owner=None
        def launch(args, pipe=False):
            errors=app.window_log(work/f'{Path(str(args[0])).name}-{len(children)}.err')
            p=subprocess.Popen([str(x) for x in args],env=env,cwd=work,stdin=subprocess.PIPE if pipe else subprocess.DEVNULL,
                               stdout=subprocess.PIPE if pipe else subprocess.DEVNULL,stderr=errors)
            errors.close()
            children.append(p);return p
        def call(op,args=None,v=1):
            owner.stdin.write(json.dumps({'v':v,'op':op,'args':args or {}}).encode()+b'\n');owner.stdin.flush()
            require(bool(select.select([owner.stdout],[],[],10)[0]),'owner reply deadline')
            result=json.loads(owner.stdout.readline());require(result.get('ok') is True,'owner RPC '+op);return result['result']
        def rows():
            return trace.read_text().splitlines() if trace.exists() else []
        def count(): return sum(line.startswith('frame,') for line in rows())
        def xdo(*args):
            p=subprocess.run(['xdotool',*map(str,args)],env=env,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,timeout=10)
            require(p.returncode==0,'private X11 input');return p.stdout.decode().strip()
        try:
            server=launch(app.server_argv(bins,sock));until(lambda:sock.exists() or (server.poll() is not None and require(False,'server startup')),'server startup')
            owner=launch([app.agent_gate(bins),'owner',sock],True)
            tab=call('open_tab',{'rows':24,'cols':80,'allow_agent':False})['tab_id']
            call('run',{'tab_id':tab,'argv':[sys.executable,str(reader)],'cwd':str(work)})
            until(lambda:'READY' in ''.join(call('screen',{'tab_id':tab},4)['lines']),'shell ready')
            window=launch([app.window_binary(bins),'--socket',sock,'--config',config])
            until(lambda:count()>0 or (window.poll() is not None and require(False,'window startup')),'first frame')
            def window_id():
                require(window.poll() is None, 'window remained alive')
                result=subprocess.run(['xdotool','search','--onlyvisible','--pid',str(window.pid)],env=env,
                                      stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,timeout=10)
                ids=result.stdout.decode().splitlines()
                return ids[0] if result.returncode == 0 and ids else None
            wid=until(window_id,'window identity')
            xdo('windowfocus','--sync',wid);time.sleep(4)
            before=count();time.sleep(2);idle=count()-before
            require(idle==0,f'idle frames: expected 0, observed {idle}')
            xdo('key','--window',wid,'x')
            try:
                until(lambda:(work/'received').exists() and (work/'received').read_bytes()==b'x' and
                      'ECHO:x' in ''.join(call('screen',{'tab_id':tab},4)['lines']),'key echo in PTY')
            except RuntimeError as error:
                keys=sum(line.startswith('key,') for line in rows())
                raise RuntimeError(f'{error}; traced key events={keys}, new frames={count()-before}') from error
            until(lambda:count()>before,'key frame');time.sleep(2);frames=count()-before
            call('close_tab',{'tab_id':tab})
            return idle,frames
        except BaseException:
            # The scratch folder goes when run() returns: show the windows' and server's error output first.
            for child in reversed(children): stop(child)
            app.print_window_errors()
            raise
        finally:
            for child in reversed(children): stop(child)


def main():
    idle,frames=run({'tools_panel':'off'})
    require(1<=frames<=2,f'tools panel off: echo frames in 2 s: expected 1..2, observed {frames}')
    idle_on,frames_on=run({})
    require(idle_on==0,f'idle frames with the Files tool: expected 0, observed {idle_on}')
    require(2<=frames_on<=3,f'Files tool shown: echo + one Files frame in 2 s: expected 2..3, observed {frames_on}')
    print(f'PASS: real window idle {idle} and {idle_on} frames / 2 s; key echo {frames} frame(s) with the tools '
          f'panel off, {frames_on} with the Files tool showing the new file')


if __name__ == '__main__':
    try: main()
    except (OSError,ValueError,RuntimeError,subprocess.TimeoutExpired) as error:
        print(f'FAIL: M12 real-window idle: {error}',file=sys.stderr);sys.exit(1)
