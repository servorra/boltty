#!/usr/bin/env python3
"""M12 click check: private real window, actual pointer, server workspace.

The window chrome's clicks, each control found by its label in the window's control record
(scripts/window-chrome/RECORD.md) and clicked with the real pointer at its box's centre: the tools panel's "Agents"
segment, then the pane's "Agent access to ..." switch turns access on; "New tab" makes 2 sessions; a click on the
first tab selects session 0; two splits (Ctrl+Shift+D) make 2 then 3 panes; a click on the second tab selects
session 1. The window is $BOLTTY_BIN, its server the boltty-server beside it, and the owner helper
boltty-agent-gate comes from CARGO_TARGET_DIR's release or debug folder. BOLTTY_GATE_FAULT=click leaves out the
"New tab" click.
"""
import json
import os
from pathlib import Path
import importlib.util as _config_xml_util
_config_xml_spec = _config_xml_util.spec_from_file_location('boltty_config_xml', Path(__file__).with_name('boltty_config_xml.py'))
config_xml = _config_xml_util.module_from_spec(_config_xml_spec)
_config_xml_spec.loader.exec_module(config_xml)  # config.xml writer and reader shared by the gate harnesses
import select
import subprocess
import sys
import tempfile
import time
from boltty_config_xml import mark_logo_shown


def require(ok, label):
    if not ok: raise RuntimeError(label)


def until(fn, label, seconds=10):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        value=fn()
        if value:return value
        time.sleep(.05)
    raise RuntimeError(label)


def stop(p):
    if p.poll() is None:p.terminate()
    try:p.wait(timeout=5)
    except subprocess.TimeoutExpired:p.kill();p.wait(timeout=5)


def record_controls(path):
    """The main window's controls from the control record's latest main-window screen line. The window may be
    writing its last line as it is read; only that unfinished last line is skipped."""
    text=Path(path).read_text() if Path(path).exists() else ''
    raw=text.splitlines()
    if raw and not text.endswith('\n'):raw=raw[:-1]
    lines=[json.loads(l) for l in raw if l.strip()]
    screens=[l for l in lines if l.get('record')=='screen' and l.get('screen')=='main-window']
    return screens[-1]['controls'] if screens else []


def record_centre(path,pick,label):
    """The centre of the control the record lists for pick(control), waiting for it to be drawn."""
    def find():
        hits=[c for c in record_controls(path) if pick(c)]
        return min(hits,key=lambda c:c['box'][0]) if hits else None
    try:c=until(find,label,5)
    except RuntimeError:raise RuntimeError(f"{label}; the record has {[(c['kind'],c['label']) for c in record_controls(path)]}")
    x,y,w,h=c['box'];return x+w//2,y+h//2


def main_gpui(gpui):
    """The window chrome's clicks on the window `gpui` (see the module docstring)."""
    from boltty_gate_app import server_binary,start_xvfb
    target=Path(os.environ['CARGO_TARGET_DIR'])
    helper=next((d/'boltty-agent-gate' for d in (target/'release',target/'debug') if (d/'boltty-agent-gate').exists()),None)
    require(helper,f'the owner helper boltty-agent-gate is built in {target}/release or debug')
    with tempfile.TemporaryDirectory(prefix='m12-click-',dir=target) as tmp:
        work=Path(tmp)
        env={k:v for k,v in os.environ.items() if not any(x in k.upper() for x in ('KEY','TOKEN','SECRET','PASSWORD','PASSWD'))}
        for key in ('WAYLAND_DISPLAY','DBUS_SESSION_BUS_ADDRESS'):env.pop(key,None)
        for name in ('home','config','state','runtime'):(work/name).mkdir(mode=0o700)
        rec=work/'record.jsonl'
        mark_logo_shown(str(work/'state'))
        env.update(HOME=str(work/'home'),XDG_CONFIG_HOME=str(work/'config'),XDG_STATE_HOME=str(work/'state'),
                   XDG_RUNTIME_DIR=str(work/'runtime'),SHELL='/bin/sh',BOLTTY_CONTROL_RECORD=str(rec),GPUI_X11_SCALE_FACTOR='1')
        config=work/'config.xml';config_xml.write(config,{'animations':False,'restore_layout':False,'osc52_read':False,'osc52_write':False,'font_size':14.67,'theme':'dark'})
        sock=work/'server.sock'; children=[]; owner=None
        def launch(args,pipe=False):
            p=subprocess.Popen([str(x) for x in args],env=env,cwd=work,stdin=subprocess.PIPE if pipe else subprocess.DEVNULL,
                               stdout=subprocess.PIPE if pipe else subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            children.append(p);return p
        def call(op,args=None,v=1):
            owner.stdin.write(json.dumps({'v':v,'op':op,'args':args or {}}).encode()+b'\n');owner.stdin.flush()
            require(bool(select.select([owner.stdout],[],[],10)[0]),'owner reply deadline')
            value=json.loads(owner.stdout.readline());require(value.get('ok') is True,'owner RPC '+op);return value['result']
        def xdo(*args):
            p=subprocess.run(['xdotool',*map(str,args)],env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=10)
            require(p.returncode==0,f'xdotool {args[0]} exit {p.returncode}: {p.stderr.decode(errors="replace").strip()}');return p.stdout.decode().strip()
        try:
            # A display of its own, whatever the caller has: these are real clicks.
            display,env['DISPLAY']=start_xvfb('1400x900x24');children.append(display)
            server=launch([server_binary(gpui),'--server','--socket',sock]);until(lambda:sock.exists() or (server.poll() is not None and require(False,'server startup')),'server startup')
            owner=launch([helper,'owner',sock],True)
            tab=call('open_tab',{'rows':24,'cols':80,'allow_agent':False})['tab_id']
            call('run',{'tab_id':tab,'argv':['sh','-c','sleep 600'],'cwd':str(work)})
            window=launch([gpui,'--socket',sock,'--config',config])
            def window_id():
                require(window.poll() is None,'window remained alive')
                p=subprocess.run(['xdotool','search','--onlyvisible','--pid',str(window.pid)],env=env,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,timeout=10)
                ids=p.stdout.decode().splitlines();return ids[0] if p.returncode==0 and ids else None
            wid=until(window_id,'window identity');xdo('windowsize',wid,1240,760);xdo('windowfocus','--sync',wid);time.sleep(1.2)
            def click(x,y):
                xdo('mousemove','--window',wid,x,y);xdo('click',1)
            def workspace():return call('workspace_get',{},3)
            def pane_count(tree):
                if 'Leaf' in tree:return 1
                split=tree['Split'];return pane_count(split['first'])+pane_count(split['second'])
            def tabs():
                return sorted((c for c in record_controls(rec) if c['kind']=='tab'),key=lambda c:c['box'][0])
            def tab_centre(index):
                found=until(lambda:(t:=tabs()) and len(t)>index and t,f'tab {index + 1} in the record',5)
                x,y,w,h=found[index]['box'];return x+w//2,y+h//2
            require(len(workspace()['groups'])==1,'initial session count')
            require(call('permission_get',{'tab_id':tab},3)['allow_agent'] is False,'initial access off')
            click(*record_centre(rec,lambda c:c['kind']=='segment' and c['label']=='Agents','the tools panel\'s "Agents" segment'))
            click(*record_centre(rec,lambda c:c['kind']=='switch' and c['label'].startswith('Agent access to'),
                                 'the Agents view\'s "Agent access to ..." switch'))
            until(lambda:call('permission_get',{'tab_id':tab},3)['allow_agent'] is True,'access switch toggles permission')
            print('PASS: tools panel access switch toggles owner permission off → on')
            if os.environ.get('BOLTTY_GATE_FAULT')!='click':
                click(*record_centre(rec,lambda c:c['label']=='New tab','the "New tab" button'))
            try:until(lambda:len(workspace()['groups'])==2,'new tab session count',3)
            except RuntimeError:
                raise RuntimeError(f"new tab sessions: expected 2, observed {len(workspace()['groups'])}")
            print('PASS: real New tab click: sessions 1 → 2')
            click(*tab_centre(0))
            until(lambda:workspace()['active']==0,'first session selected')
            for expected in (2,3):
                xdo('key','--window',wid,'ctrl+shift+d')
                until(lambda:pane_count(workspace()['groups'][0]['layout'])==expected,f'split creates {expected} panes')
                time.sleep(.2)
            click(*tab_centre(1))
            until(lambda:workspace()['active']==1,'second session selected')
            print('PASS: 1 → 2 → 3 panes; a click on the second tab selected the second session')
        finally:
            for p in reversed(children):stop(p)


def main():
    window=os.environ.get('BOLTTY_BIN')
    require(window,'BOLTTY_BIN names the window to drive')
    return main_gpui(window)


if __name__=='__main__':
    try:main()
    except (OSError,ValueError,RuntimeError,subprocess.TimeoutExpired) as error:
        print(f'FAIL: M12 click: {error}',file=sys.stderr);sys.exit(1)
