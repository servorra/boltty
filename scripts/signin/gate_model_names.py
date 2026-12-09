#!/usr/bin/python3
"""Gate for model names `[auth]/provider/model` (designs/signin-prompts-plan.md section 3, checks 14, 15, 16, 19).

Usage: gate_model_names.py [--app PATH] [--probe PATH] [--fault NAME] [--only 14,15,...] [--keep]

Runs boltty-state's probe (--probe, else $BOLTTY_AI_CONFIG_PROBE, else `ai_config_probe` beside --app):
  ai_config_probe --name TEXT                     {"ok", "auth", "provider", "model"} or {"ok": false, "error"}
  ai_config_probe --file F                        {"ok", "error", "ai"}
  ai_config_probe --file F --resolve NAME --keys P,... --signins P,...   {"ok", "name"} or {"ok": false, "error"}
  ai_config_probe --file F --migrate              {"ok", "changed", "text"}: the file after the one-time rename
Faults reach it as $BOLTTY_STATE_FAULT. The window's half (17, 18, 20: the card rows, the names on screen, the removal
lists) is in gate_names_window.py.

Expected values, fixed before the build (2026-12-09):
  14 parse      key/anthropic/x gives (key, anthropic, x); anthropic/x (null, anthropic, x); signin/xai/grok-4 (signin,
                xai, grok-4); local/qwen/qwen3-coder (null, local, qwen/qwen3-coder); signin/openai/chat-x (signin,
                openai, chat-x). Refused, the error holding the name in double quotes: key/local/x, signin/google/x,
                foo/x, key/anthropic, "". The same names as ai_models entries are refused with `ai_models entry
                "NAME"`. Fault name-key-local-ok.
  15 bare       anthropic/claude-sonnet-5-5 resolves to key/anthropic/claude-sonnet-5-5 with a key (with or without a
                sign-in), to signin/anthropic/claude-sonnet-5-5 with only a sign-in, and with neither is refused with an
                error naming "Anthropic"; the same for xai/grok-4 and "xAI". Fault bare-name-prefers-signin.
  16 fields     entries whose name is built from their fields are read back unchanged; refused with `ai_models entry
                "NAME"` and "auth": signin/anthropic/x with no auth, key/anthropic/x with auth anthropic, signin/xai/x
                with auth anthropic; refused with `ai_models entry "NAME"`: key/anthropic/x whose model is y,
                key/openai/x whose provider is anthropic. Fault name-fields-mismatch-ok.
  19 rename     a file whose entries Boltty named earlier (`claude-sonnet-5-5` and `grok-4 (xAI)`) and one named by
                hand (`my fast one`), with ai_default, ai_ask_model and ai_panel_model naming them: --migrate gives
                changed true, the names key/anthropic/claude-sonnet-5-5 and key/xai/grok-4, `my fast one` unchanged,
                and the three choices following; --migrate of that text gives changed false and the same text. Fault
                rename-every-load.
"""

import json
import os
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import signin_kit as sk

FAULTS = {
    "name-key-local-ok": ["14"],
    "bare-name-prefers-signin": ["15"],
    "name-fields-mismatch-ok": ["16"],
    "rename-every-load": ["19"],
}
G = sk.Gate("gate-model-names", FAULTS)


def probe(app, fault, work, args, config=None):
    path = None
    for candidate in (os.environ.get("BOLTTY_AI_CONFIG_PROBE"), Path(app).with_name("ai_config_probe")):
        if candidate and Path(candidate).is_file():
            path = Path(candidate)
            break
    if path is None:
        raise sk.Fail("setup: no ai_config_probe (give --probe, $BOLTTY_AI_CONFIG_PROBE, or put it beside --app)")
    extra = []
    if config is not None:
        file = Path(work) / f"config-{len(list(Path(work).iterdir()))}.json"
        file.write_text(config if isinstance(config, str) else json.dumps(config), encoding="utf-8")
        extra = ["--file", str(file)]
    env = {"PATH": "/usr/bin:/bin", "HOME": str(work), "LANG": "C.UTF-8"}
    if fault:
        env["BOLTTY_STATE_FAULT"] = fault
    done = subprocess.run([str(path), *extra, *args], env=env, capture_output=True, text=True, timeout=30, check=False)
    try:
        return json.loads(done.stdout)
    except ValueError as error:
        raise sk.Fail(
            f"the probe printed no JSON (exit {done.returncode}): {done.stdout[:200]!r} {done.stderr[:200]!r}"
        ) from error


def entry(name, provider, model, protocol=None, auth=None, kind="cloud"):
    e = {
        "name": name,
        "kind": kind,
        "provider": provider,
        "protocol": protocol or ("anthropic" if provider == "anthropic" else "openai"),
        "url": {
            "anthropic": "https://api.anthropic.com",
            "xai": "https://api.x.ai/v1",
            "openai": "https://api.openai.com/v1",
            "local": "http://127.0.0.1:1234/v1",
        }[provider],
        "model": model,
    }
    if auth:
        e["auth"] = auth
        e["protocol"] = "anthropic" if auth == "anthropic" else "responses"
    return e


@G.check("14", "parse")
def c14(g, app, fault, keep):
    wrong, work = [], sk.scratch("boltty-mn14-")
    good = {
        "key/anthropic/x": ("key", "anthropic", "x"),
        "anthropic/x": (None, "anthropic", "x"),
        "signin/xai/grok-4": ("signin", "xai", "grok-4"),
        "local/qwen/qwen3-coder": (None, "local", "qwen/qwen3-coder"),
        "signin/openai/chat-x": ("signin", "openai", "chat-x"),
    }
    for name, want in good.items():
        got = probe(app, fault, work, ["--name", name])
        if not got.get("ok") or (got.get("auth"), got.get("provider"), got.get("model")) != want:
            wrong.append(f"{name!r}: {got}")
    for name in ("key/local/x", "signin/google/x", "foo/x", "key/anthropic", ""):
        got = probe(app, fault, work, ["--name", name])
        if got.get("ok") or f'"{name}"' not in (got.get("error") or ""):
            wrong.append(f"{name!r} not refused naming it: {got}")
        bad = entry(name, "local" if "local" in name else "anthropic", "x")
        got = probe(app, fault, work, [], {"ai_models": [bad], "ai_default": name})
        if got.get("ok") or f'ai_models entry "{name}"' not in (got.get("error") or ""):
            wrong.append(f"entry {name!r} not refused naming it: {got.get('error') or 'accepted'}")
    g.say("14", wrong)
    sk.remove_folder(work, keep)


@G.check("15", "bare")
def c15(g, app, fault, keep):
    wrong, work = [], sk.scratch("boltty-mn15-")
    for provider, model, shown in (("anthropic", "claude-sonnet-5-5", "Anthropic"), ("xai", "grok-4", "xAI")):
        config = {
            "ai_models": [
                entry(f"key/{provider}/{model}", provider, model),
                entry(f"signin/{provider}/{model}", provider, model, auth=provider),
            ],
            "ai_default": f"key/{provider}/{model}",
        }
        bare = f"{provider}/{model}"
        for keys, signins, want in (
            ([provider], [], f"key/{bare}"),
            ([provider], [provider], f"key/{bare}"),
            ([], [provider], f"signin/{bare}"),
        ):
            got = probe(
                app, fault, work, ["--resolve", bare, "--keys", ",".join(keys), "--signins", ",".join(signins)], config
            )
            if not got.get("ok") or got.get("name") != want:
                wrong.append(f"{bare} with keys {keys} sign-ins {signins}: {got}, want {want}")
        got = probe(app, fault, work, ["--resolve", bare, "--keys", "", "--signins", ""], config)
        if got.get("ok") or shown not in (got.get("error") or ""):
            wrong.append(f"{bare} with neither: {got}")
    g.say("15", wrong)
    sk.remove_folder(work, keep)


@G.check("16", "fields")
def c16(g, app, fault, keep):
    wrong, work = [], sk.scratch("boltty-mn16-")
    fine = [
        entry("key/anthropic/claude-sonnet-5-5", "anthropic", "claude-sonnet-5-5"),
        entry("signin/anthropic/claude-sonnet-5-5", "anthropic", "claude-sonnet-5-5", auth="anthropic"),
        entry("signin/xai/grok-4", "xai", "grok-4", auth="xai"),
        entry("local/qwen/qwen3-coder", "local", "qwen/qwen3-coder", kind="local"),
    ]
    got = probe(app, fault, work, [], {"ai_models": fine, "ai_default": fine[0]["name"]})
    names = [e.get("name") for e in (got.get("ai") or {}).get("ai_models") or []]
    if not got.get("ok") or names != [e["name"] for e in fine]:
        wrong.append(f"well-formed entries: {got.get('error') or names}")
    with_auth = [
        entry("signin/anthropic/x", "anthropic", "x"),
        entry("key/anthropic/x", "anthropic", "x", auth="anthropic"),
        entry("signin/xai/x", "xai", "x", auth="anthropic"),
    ]
    other = [entry("key/anthropic/x", "anthropic", "y"), entry("key/openai/x", "anthropic", "x")]
    for bad in with_auth + other:
        got = probe(app, fault, work, [], {"ai_models": [bad], "ai_default": bad["name"]})
        error = got.get("error") or ""
        need = [f'ai_models entry "{bad["name"]}"'] + (["auth"] if bad in with_auth else [])
        if got.get("ok") or not all(w in error for w in need):
            wrong.append(
                f"{bad['name']} ({bad['provider']}, {bad['model']}, auth {bad.get('auth')}): {error or 'accepted'}"
            )
    g.say("16", wrong)
    sk.remove_folder(work, keep)


@G.check("19", "rename")
def c19(g, app, fault, keep):
    wrong, work = [], sk.scratch("boltty-mn19-")
    old = {
        "ai_models": [
            entry("claude-sonnet-5-5", "anthropic", "claude-sonnet-5-5"),
            entry("grok-4 (xAI)", "xai", "grok-4"),
            entry("my fast one", "local", "qwen3-coder", kind="local"),
        ],
        "ai_default": "claude-sonnet-5-5",
        "ai_ask_model": "grok-4 (xAI)",
        "ai_panel_model": "my fast one",
    }
    first = probe(app, fault, work, ["--migrate"], old)
    if not first.get("ok") or first.get("changed") is not True:
        wrong.append(f"the first load: {first}")
    else:
        text = first.get("text") or ""
        read = probe(app, None, work, [], text)
        ai = read.get("ai") or {}
        names = [e.get("name") for e in ai.get("ai_models") or []]
        if names != ["key/anthropic/claude-sonnet-5-5", "key/xai/grok-4", "my fast one"]:
            wrong.append(f"names after the rename: {names}")
        choices = (ai.get("ai_default"), ai.get("ai_ask_model"), ai.get("ai_panel_model"))
        if choices != ("key/anthropic/claude-sonnet-5-5", "key/xai/grok-4", "my fast one"):
            wrong.append(f"the choices after the rename: {choices}")
        second = probe(app, fault, work, ["--migrate"], text)
        if not second.get("ok") or second.get("changed") is not False or second.get("text") != text:
            wrong.append(f"the second load changed it again: {second.get('changed')}")
    g.say("19", wrong)
    sk.remove_folder(work, keep)


if __name__ == "__main__":
    sys.exit(G.main(sys.argv[1:]))
