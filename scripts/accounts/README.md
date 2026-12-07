# Accounts & models gates

Gates for Settings > Accounts & models: the page, keys and requests, and the ChatGPT sign-in. The expected results were
worked out before the build from the approved mockup (`mockups/accounts.html`) and the design the gates follow
(`designs/gates-accounts.md`, which also lists every planted fault and the record contract the build has to draw).

| Gate | Checks | Needs |
|---|---|---|
| `gate_accounts_page.py` | AP1 to AP18: the page in a real window | a built `boltty`, the control record, a private keyring |
| `gate_accounts_keys.py` | AK1 to AK15: where keys live, what is sent, what is never written | the same, plus `boltty-server` beside it |
| `gate_accounts_signin.py` | AO1 to AO15: the ChatGPT sign-in against a fake of OpenAI's service | the same, plus the two test seams below |

Each prints `PASS Xn name` or `FAIL Xn name: why`, then `PASS` or `FAIL` as its last line, and exits 0 or 1.
Usage: `gate_accounts_<part>.py [--app PATH] [--fault NAME] [--only Xn] [--keep]`. Each gate holds a literal `FAULTS` map at module level (fault to the checks it must fail), which gate-final reads. A check is shown to fail once with
its planted fault (`--fault NAME`, passed to the build as `BOLTTY_CONTROL_FAULT`) before it counts.

AP15 and AO12 open a remote window through the remote window gate's harness (`scripts/remote/gate_remote_window.py`),
so they need `ssh`, `sshd` and the pieces that gate needs. AO4 skips one case it cannot send from one machine (a callback
from a non-loopback address) and says so.

The gates use private sockets, a private session bus and keyring, and scratch folders only. They never install a package,
and never touch, stop, restart or signal a session server that is not their own.

## Files

- `accounts_kit.py`: what the three gates share: the window with the page's seams, the keyring's items, the record
  contract helpers, the leak scan, process and socket helpers, the check runner.
- `fake_provider.py`: a model provider on loopback that checks the key it is sent (`--require-key`), lists models for both
  protocols and refuses on request (`http-401`, `http-403`, `http-500`, `http-401-echo` whose error repeats the key,
  `stall`). One JSON line per request in its log, with a `keyed` flag.
- `fake_oauth_server.py`: the ChatGPT sign-in as the research reads OpenAI's docs, and nothing of OpenAI's: dynamic client
  registration, authorize (the gate plays the browser), the token endpoint with the PKCE check, refresh rotation and
  `refresh_token_reused`, and `/v1/models` and `/v1/responses` as the resource. Scenario words: `deny`, `expire`,
  `refuse-refresh`.

The gates reuse the AI help kit (`scripts/ai-help/gate_ai_help.py`, `gate_ai_help_api.py`, `gate_ai_settings.py`,
`gate_ai_config.py`) and change none of it.

## What the build has to give the gates

Test seams, honoured only while the control record is on (as `BOLTTY_CONTROL_FAULT` is) and ignored in a normal run:

- `BOLTTY_GATE_PROVIDER_URLS`: JSON `{"anthropic": url, "openai": url, "xai": url, "google": url}`, the cards' addresses.
- `BOLTTY_GATE_OPENAI_BASE`: JSON `{"authorize": url, "token": url, "api": url, "jwks": url, "issuer": url}`, the ChatGPT sign-in's
  endpoints.
- The sign-in URL goes to the control record's `signin-url` landmark instead of a browser.

The record contract (landmarks, fields, control groups) is section 7 of the design; the sign-in record in the keyring is
its D8.

## Proof status

Written against the design, with both fakes checked against their own contracts (`runs`-free self test of the fakes
only). The gates themselves have not run: there is no build with the page yet. Each check is proved once with its planted
fault when the first build exists.
