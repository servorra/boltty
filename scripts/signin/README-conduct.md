# Conduct gates: caching, the context window, retries, tools, compaction, saved conversations

These gates check how Boltty's own AI (Ask and the panel) talks to a provider and keeps its conversations. They drive a
private `boltty-server` over its owner socket against a stand-in provider on loopback. No real provider is called, no
account is signed in, and nothing touches a running Boltty server. The contract they are written against is
`designs/gates-signin-conduct.md` in the project workspace.

| File | What it is |
|---|---|
| `conduct_fake.py` | the stand-in provider: Anthropic Messages, chat completions and Responses streams, scripted answers, token counts by the rule ceil(bytes / 4), a log that keeps each request body byte for byte |
| `conduct_kit.py` | what the gates share: the private server (stop, kill, start again on the same folders), the connection, the raw-span reader that compares request parts byte for byte, planted saved conversations |
| `check_conduct_fake.py` | proves the stand-in and the kit (C1 to C8), with its own planted faults |
| `gate_conduct_cache.py` | D32 to D38, D40 to D45: caching, the context window, retries |
| `gate_conduct_tools.py` | E47 to E53: the four tools and their turn cap |
| `gate_conduct_compact.py` | F54 to F65: compaction |
| `gate_conduct_store.py` | G67 to G73: saved conversations |
| `gate_conduct_window.py` | W37, W39 (field), W45, W63 (notice), W65: what the window draws for the context window, the cache share and compaction |

Run one with `bin/gate-env python3 scripts/signin/gate_conduct_store.py --app target/release/boltty`; `--only G68` runs one
check, `--fault NAME` plants a fault in the server (the gate must then print FAIL for the checks its `FAULTS` map lists)
and `--keep` keeps the scratch folder. Each prints `PASS Xn name` or `FAIL Xn name: why` and ends with `PASS` or `FAIL`.
