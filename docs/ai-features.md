# AI features

AI features (Ask, the help panel and coding agents in panes) are on by default. At first start a card over the
dimmed window says so: "AI features are on: Ask, the help panel and coding agents in panes. Nothing is sent to a
model until you add one." with **Keep them on** and **Turn off**. Enter and Escape keep them on. Either answer is
saved (`ai_features_asked` true, and `post_ai` true for **Turn off**), so the card does not come back; a card left
unanswered saves nothing, AI features stay on and the next start shows it again. The card never shows with
`--post-ai`, nor while the settings file does not parse. Nothing is sent to a model until you add one in Settings >
AI help.

Settings → General → **AI features** turns them on or off later; its Reset to default turns them back on and keeps the
card answered. With AI features off, agents are blocked while your terminals, shells, owner API and secret masking
stay available. Server enforcement, command-line startup and MCP refusal are connected.

## Turn AI features off

Set `{"post_ai":true}` in your [config file](config.md), or start with:

```sh
boltty --post-ai
```

The server applies config changes live. An authenticated owner can also use the
[v4 post_ai operation](agent-api.md#version-4-agent-control-events-and-owner-safety-controls).

- New agent connections and requests are refused, including requests that skip hello.
- Existing agents are disconnected and pending waits are cancelled.
- Agent hello reports `agents are off (AI features are turned off)`.
- `boltty-cli mcp` exits with status 2 and that message, even if its own config says false
  but the target server has AI features turned off.
- Existing shells and owner connections stay alive.

**`--post-ai` keeps AI features off at the target server until it restarts**, including when attaching to an
existing server. Config edits and owner RPC cannot turn them back on then; the switch shows "Restart the server
without --post-ai to turn AI features on: run boltty-cli server restart." (the command starts the new server
without --post-ai; Restart session server in a window started with --post-ai keeps it, see
[the session server](terminal.md#the-session-server))

Otherwise, set `post_ai` to false (or turn the switch on) to turn AI features on again. Revoked permissions are not
restored: the owner must explicitly resume agents and grant the required tab permissions again.

## Window controls

The switch applies at once. With AI features off, the window hides Agents, the right
column, agent badges and access switches; terminal panes use the freed width.
At the 1240×760 reference size, pane A is 952 pixels wide with 116 columns.
Settings → Agents provides explicit Resume and per-pane grants after AI features are turned on again.

Tabs, splits, Settings, themes, search, compose, the editor and masking remain available.
The command palette leaves out its agent entries, and command cards offer Copy and Rerun
but not Ask agent.

See [verification results](m12-postai-results.md) and [agent access](getting-started.md#agents-and-safety).
