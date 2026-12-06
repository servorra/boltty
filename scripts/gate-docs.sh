#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
trap 'rc=$?; if (( rc != 0 )); then echo "FAIL: documentation" >&2; fi' EXIT
python3 - <<'PY'
import json, os, pathlib, re, sys
from urllib.parse import unquote, urlsplit
root = pathlib.Path.cwd()
def read(path):
    return (root / path).read_text()
def check(label, expected, actual):
    if expected != actual:
        sys.exit(f'FAIL: {label}: missing={sorted(expected-actual)}, extra={sorted(actual-expected)}')
def require(ok, message):
    if not ok:
        sys.exit('FAIL: ' + message)
# These inventories read Rust dispatch/key handlers, not a second feature list.
# Skip quoted braces and comments when delimiting functions/matches. This is a
# lexical inventory of the current handlers, not a general Rust semantic parser.
TOKEN = re.compile(r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])\'|[{}()]', re.S)
def body_at(text, opening):
    depth = 0
    for token in TOKEN.finditer(text, opening):
        value = token.group()
        if value == '{': depth += 1
        elif value == '}':
            depth -= 1
            if depth == 0: return text[opening+1:token.start()]
    raise ValueError('unterminated source block')
def function(text, name):
    match = re.search(r'\bfn\s+' + re.escape(name) + r'\s*(?:<[^\n]*?>)?\s*\(', text)
    if not match: raise ValueError('source function missing: ' + name)
    return body_at(text, text.index('{', match.end()))
def blocks(text, pattern):
    return [body_at(text, m.end()-1) for m in re.finditer(pattern, text)]
def depth_at(text, end):
    depth = 0
    for token in TOKEN.finditer(text, 0, end):
        if token.group() in ('{','('): depth += 1
        elif token.group() in ('}',')'): depth -= 1
    return depth
def arm_details(text):
    pattern = r'(?m)^[ \t]*((?:"[^"\n]+"[ \t]*(?:\|[ \t]*)?)+)([^\n]*?)=>'
    hits = [m for m in re.finditer(pattern, text) if depth_at(text,m.start()) == 0]
    for n,m in enumerate(hits):
        yield re.findall(r'"([^"\n]+)"', m.group(1)), m.group(2), text[m.end():hits[n+1].start() if n+1<len(hits) else len(text)]
def arms(text):
    return {name for names,_,_ in arm_details(text) for name in names}
def operations(source, name, variable):
    return set().union(*(arms(b) for b in blocks(function(source,name),r'\bmatch\s+'+variable+r'\s*\{')))
def table(source, name):
    # A settings table's keys: the first string of each tuple in `const NAME: [...] = [...];`.
    match = re.search(r'\bconst\s+' + name + r'\b[^=]*=\s*\[(.*?)\];', source, re.S)
    names = set(re.findall(r'\(\s*"([a-z0-9_]+)"', match.group(1))) if match else set()
    require(bool(names), 'source key table missing: ' + name)
    return names
def binding_labels(source, planted):
    # Every chord of the BINDINGS table. An entry this cannot read fails the gate instead of going unchecked.
    match = re.search(r'\bconst\s+BINDINGS\b[^=]*=\s*&\[(.*?)\n\];', source, re.S)
    require(match is not None, 'source key table missing: BINDINGS')
    table_text = match.group(1)
    if planted: table_text += '\n    bind(Mods::CTRL_ALT, Key::F(12), Action::ZoomReset),'
    modifiers = {name: {m for m in ('ctrl','alt','shift') if re.search(r'\b'+m+r':\s*true', body)}
                 for name, body in re.findall(r'\bconst\s+(\w+):\s*Self\s*=\s*Self\s*\{(.*?)\}', source, re.S)}
    for alias, name in re.findall(r'\bconst\s+(\w+):\s*Mods\s*=\s*Mods::(\w+);', source):
        if name in modifiers: modifiers[alias] = modifiers[name]
    spelled = dict(re.findall(r'\bKey::(\w+)\s*=>\s*"([^"]+)"\.into\(\)', function(source,'label')))
    entry = r"\bbind\(\s*(?:Mods::)?(\w+)\s*,\s*Key::(\w+)(?:\(\s*('(?:\\.|[^'\\])'|\d+)\s*\))?\s*,\s*Action::\w+"
    entries = re.findall(entry, table_text)
    require(bool(entries) and len(entries) == len(re.findall(r'\bbind\(', table_text)),
            'a BINDINGS entry the gate cannot read')
    labels = set()
    for mods, key, value in entries:
        require(mods in modifiers and (key in ('Char','F') or key in spelled),
                f'a BINDINGS entry the gate cannot name: {mods}, {key}')
        held = [m.title() for m in ('ctrl','alt','shift') if m in modifiers[mods]]
        name = value[1:-1].removeprefix('\\').upper() if key == 'Char' else 'F'+value if key == 'F' else spelled[key]
        labels.add('+'.join(held+[name]))
    return labels
def window_keys(side_source, tree_source):
    # Keys the window handles outside BINDINGS: the tab switcher, the tab numbers and the line style letters.
    # Each is read from the condition that guards it; a handler written another way fails the gate.
    def one(pattern, code, what):
        found = list(re.finditer(pattern, code, re.S))
        require(len(found) == 1, 'a window key handler the gate cannot read: ' + what)
        return found[0]
    side = function(side_source,'side_filter_key')
    # What follows this guard is the filter field's own typing.
    guard = r'if !self\.vertical\(\) \|\| !self\.side\.field\.is_focused\(window\)'
    side = side[:one(guard, side, "the filter field's guard").start()]
    one(r'modifiers\.control\s*&&\s*!modifiers\.alt\s*&&\s*keystroke\.key\s*==\s*"tab"\s*\{\s*'
        r'self\.step_tab_switcher\(modifiers\.shift\b', side, 'the tab switcher')
    labels = {'Ctrl+Tab','Ctrl+Shift+Tab'}
    first, last = one(r'modifiers\.control\s*&&\s*!modifiers\.shift\s*&&\s*!modifiers\.alt\s*&&\s*'
                      r'let Some\(number\) = keystroke\s*\.key\s*\.parse::<usize>\(\)[^{]*?'
                      r'\((\d)\.\.=(\d)\)\.contains\(number\)', side, 'the tab numbers').groups()
    labels |= {f'Ctrl+{n}' for n in range(int(first), int(last)+1)}
    side_letter = one(r'keystroke\.key\s*==\s*"([a-z])"\s*&&\s*!modifiers\.control\s*&&\s*!modifiers\.alt\b.*?'
                      r'\.step\(modifiers\.shift,\s*LineStyle::SIDE_TABS\)', side,
                      "the side tabs' line style letter").group(1)
    compared = sorted(re.findall(r'keystroke\.key\s*[!=]=\s*"([^"]+)"', side))
    require(compared == sorted(['escape','tab',side_letter]),
            f'the side tabs compare the keys {compared}; the gate reads the switcher, the numbers and one letter')
    tree = function(tree_source,'files_tree_key')
    tree_letter = one(r'keystroke\.key\s*!=\s*"([a-z])"\s*\|\|\s*modifiers\.control\s*\|\|\s*modifiers\.alt\b[^{]*'
                      r'\{\s*return;.*?\.step\(modifiers\.shift,\s*LineStyle::FILES_TREE\)', tree,
                      "the Files tree's line style letter").group(1)
    require(len(re.findall(r'keystroke\.key\b', tree)) == 1, 'the Files tree reads more than its line style letter')
    for prefix, letter in (('Side tabs',side_letter), ('Files tree',tree_letter)):
        labels |= {f'{prefix}:{letter.upper()}', f'{prefix}:Shift+{letter.upper()}'}
    return labels

fault = os.environ.get('BOLTTY_GATE_FAULT','')
require(fault in ('','docs','keys','window-keys','docs-key'), 'unknown documentation fault')
# Config::from_json reads through read_json, which matches most keys itself and hands the AI help and editor keys
# to their own modules. A group the gate does not follow must fail it, or that group's keys would go unchecked.
config = read('crates/boltty-state/src/config.rs')
require('Self::read_json(' in function(config,'from_json'), 'Config::from_json no longer reads through read_json')
reader = function(config,'read_json')
groups = set(re.findall(r'crate::(\w+)::(?:\w+::)?owns\(key\)', reader))
require(groups == {'ai_config','editor_config'},
        f'config.rs hands keys to {sorted(groups)}; the gate follows ai_config and editor_config')
keys = arms(blocks(reader,r'match key\.as_str\(\)\s*\{')[0])
ai_config = read('crates/boltty-state/src/ai_config.rs')
keys |= operations(ai_config,'apply','key') | table(ai_config,'NUMBERS')
editor_config = read('crates/boltty-state/src/editor_config.rs')
keys |= operations(editor_config,'apply','key') | table(editor_config,'NUMBERS') | table(editor_config,'BOOLS')
doc_keys = set(re.findall(r'^\| `([a-z0-9_]+)` \|',read('docs/config.md'),re.M))
if fault == 'docs': doc_keys.add('made_up_config_key')
check('config keys',keys,doc_keys)

shortcuts = set()
# The text-mode editor reads its terminal's keys.
tui = function(read('crates/boltty-cli/src/tui.rs'),'key')
shortcuts.update('TUI:F'+n for n in re.findall(r'KeyCode::F\((\d+)\)',tui))
for name in set(re.findall(r'KeyCode::(\w+)',tui))-{'Char','F'}:
    shortcuts.add('TUI:'+{'Esc':'Escape','BackTab':'Shift+Tab'}.get(name,name))
confirm = blocks(tui,r'if self\.confirm\s*\{')[0]
shortcuts.update('TUI:'+c.upper() for c in re.findall(r"'([ynYN])'",confirm))
for condition in re.findall(r'if ctrl[^\n{]*',tui):
    shortcuts.update('TUI:Ctrl+'+c.upper() for c in re.findall(r"'([a-z])'",condition))
for block in blocks(tui,r'if ctrl\s*\{'):
    shortcuts.update('TUI:Ctrl+'+c.upper() for c in re.findall(r"KeyCode::Char\('([a-z])'\)",block))
for movement in re.findall(r'((?:KeyCode::\w+\s*(?:\|\s*)?)+)=>\s*self\.move_cursor\(',tui):
    shortcuts.update('TUI:Shift+'+x for x in re.findall(r'KeyCode::(\w+)',movement))
# The window's shortcuts are a table of data. Each entry is written out as Chord::label writes it.
shortcuts.update(binding_labels(read('crates/boltty-state/src/keys.rs'), planted=fault == 'keys'))
side_tabs = read('crates/boltty/src/main_window/side_tabs.rs')
files_tree = read('crates/boltty/src/main_window/tools.rs')
if fault == 'window-keys':
    # In memory, the Files tree answers another letter than the one the docs name.
    require('keystroke.key != "l"' in files_tree, 'the window-keys fault found nothing to change')
    files_tree = files_tree.replace('keystroke.key != "l"', 'keystroke.key != "k"')
shortcuts.update(window_keys(side_tabs, files_tree))
# The history panel's key is the command input's own, read from its guard; a guard written another way fails the gate.
history = function(read('crates/boltty/src/pane/command.rs'), 'history_panel_key')
guard = re.findall(r"chord\.key\s*==\s*Key::Char\('([a-z])'\)\s*&&\s*chord\.mods\.ctrl\s*&&\s*!chord\.mods\.shift"
                   r"\s*&&\s*!chord\.mods\.alt", history)
require(len(guard) == 1, "the history panel's key handler the gate cannot read")
shortcuts.add('Ctrl+' + guard[0].upper())
# docs/shortcuts.md is checked for what a reader needs: every key the code has is on the page, in any column and in
# any readable form, and the page names no key the code lacks where it states the keys this inventory reads. The first
# rule (each first-column cell equal to an inventory label such as `TUI:Ctrl+S`) was worked out for the page's layout,
# not for its readers, and is replaced (2026-12-06).
KEY = re.compile(r'(?:(?:Ctrl|Alt|Shift|Super)\+)*(?:[A-Z0-9]|F\d{1,2}|Enter|Escape|Tab|Backspace|Delete|Insert|Space'
                 r'|Up|Down|Left|Right|Home|End|PageUp|PageDown|[=+\-./\\,;`\'\[\]])')
def key_name(text):
    # One key as the page writes it, in the inventory's spelling, or None: spaces inside a key are left out
    # (`Page Up`), `Esc` is Escape and a lone letter counts in either case (`y`).
    name = re.sub(r'\s+', '', text.strip()).replace('Esc+','Escape+')
    name = 'Escape' if name == 'Esc' else name.upper() if re.fullmatch(r'[a-z]', name) else name
    return name if KEY.fullmatch(name) else None
def line_keys(line):
    # The keys on one line of the page: every `quoted` key, and in a table row the plain words of its first cell
    # (`Arrows` is Up, Down, Left and Right; a row that says "Shift plus the same key" adds Shift to its keys).
    found = {k for k in map(key_name, re.findall(r'`([^`]+)`', line)) if k}
    if line.startswith('|'):
        cell = line.split('|')[1].replace('`', '')
        words = [w for part in re.split(r',| or ', cell) for w in [part.strip()] if w]
        plain = set()
        for word in words:
            plain |= {'Up','Down','Left','Right'} if word == 'Arrows' else {k for k in [key_name(word)] if k}
        if 'Shift plus the same key' in line:
            plain |= {'Shift+'+k for k in plain}
        found |= plain
    return found
section, page = '', []
shortcut_text = read('docs/shortcuts.md')
if fault == 'docs-key':
    # In memory, the palette's table gains a row whose key the code lacks.
    require('| New tab | `Ctrl+Shift+T` |' in shortcut_text, 'the docs-key fault found nothing to change')
    shortcut_text = shortcut_text.replace('| New tab | `Ctrl+Shift+T` |',
                                          '| New tab | `Ctrl+Shift+T` |\n| Made-up command | `Ctrl+Alt+F11` |')
for line in shortcut_text.splitlines():
    heading = re.match(r'^#+ (.*)', line)
    if heading:
        section = heading.group(1).strip()
    else:
        page.append((section, line, line_keys(line)))
TUI_SECTION, SIDE_SECTION, PALETTE_SECTION = 'Text-mode editor', 'Tabs', 'Command palette'
require({s for s,_,_ in page} >= {TUI_SECTION, SIDE_SECTION, PALETTE_SECTION},
        f'docs/shortcuts.md lacks one of the sections {TUI_SECTION!r}, {SIDE_SECTION!r}, {PALETTE_SECTION!r}')
window_doc = set().union(*(k for s,_,k in page if s != TUI_SECTION))
tui_doc = set().union(*(k for s,_,k in page if s == TUI_SECTION))
side_doc = set().union(*(k for s,_,k in page if s == SIDE_SECTION))
tree_doc = set().union(*(k for _,l,k in page if 'Files tree' in l))
palette_doc = set().union(*({k for k in map(key_name, re.findall(r'`([^`]+)`', l.rsplit('|', 2)[-2])) if k}
                            for s,l,_ in page if s == PALETTE_SECTION and l.startswith('| ') and l.count('|') >= 3))
def place(prefix):
    return {k.split(':',1)[1] for k in shortcuts if k.startswith(prefix+':')}
plain = {re.sub(r'\s+','',k) for k in shortcuts if ':' not in k}
missing = sorted((plain - window_doc) | {'TUI:'+k for k in place('TUI') - tui_doc}
                 | {'Side tabs:'+k for k in place('Side tabs') - side_doc}
                 | {'Files tree:'+k for k in place('Files tree') - tree_doc})
letters = re.compile(r'(?:Shift\+)?[A-Z]')
extra = sorted({'TUI:'+k for k in tui_doc - place('TUI')} | {'palette:'+k for k in palette_doc - plain}
               | {'Side tabs:'+k for k in side_doc - place('Side tabs') if letters.fullmatch(k)}
               | {'Files tree:'+k for k in tree_doc - place('Files tree') if letters.fullmatch(k)})
require(not missing and not extra, f'shortcuts: missing={missing}, extra={extra}')

engine=read('crates/boltty-core/src/engine.rs')
agent=read('crates/boltty-core/src/agent.rs')
transport=function(read('crates/boltty-api/src/lib.rs'),'dispatch')
ops={1:operations(engine,'request','op'),
     2:operations(read('crates/boltty-core/src/actions.rs'),'palette_action','action'),
     3:operations(engine,'owner_request','op'),
     4:operations(agent,'agent_request','op')}
# Discover transport-level hello/auth/focus_set rather than overlooking them.
for m in re.finditer(r'if op == "([a-z_]+)"',transport):
    if depth_at(transport,m.start()) == 0:
        for names in ops.values(): names.add(m.group(1))
for version in ops:
    for block in blocks(transport,r'if version == '+str(version)+r'\s*\{'):
        ops[version].update(re.findall(r'if op == "([a-z_]+)"',block))
mcp_source=read('crates/boltty-cli/src/mcp.rs')
mcp_tools=set(re.findall(r'\btool\(\s*"([a-z_]+)"',function(mcp_source,'tools')))
require(bool(mcp_tools) and all(ops.values()),'empty source operation inventory')
api=read('docs/agent-api.md')
examples=re.findall(r'^Request: `([^`]+)` Response: `([^`]+)`$',api,re.M)
seen={version:set() for version in ops}
seen_tools=set()
for request,response in examples:
    try:
        req,reply=json.loads(request),json.loads(response)
        if reply['id'] != req['id']: raise ValueError('response id differs')
        if 'v' in req:
            version,op=req['v'],req['op']
            if version not in ops or op not in ops[version]: raise ValueError('unknown socket operation')
            if op in seen[version]: raise ValueError('duplicate socket example')
            if not isinstance(reply['ok'],bool): raise ValueError('missing result status')
            if ('result' if reply['ok'] else 'error') not in reply: raise ValueError('missing payload')
            seen[version].add(op)
        else:
            if req['jsonrpc']!='2.0' or reply['jsonrpc']!='2.0' or req['method']!='tools/call':
                raise ValueError('expected MCP tools/call')
            name=req['params']['name']
            if name not in mcp_tools or name in seen_tools: raise ValueError('unknown/duplicate MCP tool')
            if not isinstance(req['params']['arguments'],dict): raise ValueError('invalid MCP arguments')
            result=reply['result']
            if not isinstance(result['isError'],bool): raise ValueError('invalid MCP status')
            for content in result['content']:
                if content['type']!='text': raise ValueError('expected MCP text content')
                json.loads(content['text'])
            seen_tools.add(name)
    except (ValueError,KeyError,TypeError) as exc:
        sys.exit(f'FAIL: API example: {exc}')
for version in ops: check(f'v{version} operations',ops[version],seen[version])
check('MCP tools',mcp_tools,seen_tools)
for path in ['README.md','docs/getting-started.md','docs/config.md','docs/agent-api.md','docs/shortcuts.md','docs/design-docs-1.0.md']:
    text=read(path)
    require('coming in 1.0' not in text.lower(),f'obsolete release claim in {path}')
    for target in re.findall(r'(?<!!)\[[^\]]+\]\(([^)]+)\)',text):
        url=urlsplit(target.split()[0])
        if url.scheme or url.netloc or not url.path or url.path.startswith('/'): continue
        require(((root/path).parent/unquote(url.path)).exists(),f'broken link in {path}: {target}')
print('PASS: documentation (config, shortcuts, v1-v4, MCP tools and links)')
PY
