# Secrets

Boltty masks recognised secrets before an agent reads them, before copy and search, and before anything is sent to a model you add for [AI features](ai-features.md). Each recognised byte becomes one `*`, so the length stays the same.

This is not a universal secret scanner, and it is not a sandbox. Do not grant an agent access on the assumption that every secret will be hidden.

There is no setting for extra patterns. Boltty recognises the shapes below, plus exact values it captured when the server started, plus values it adds itself (its owner capability, a cloud model's key while that key is in use, and stored AI sign-in tokens).

## What is recognised

A token character is an ASCII letter or digit, `_` or `-`.

| Shape | When it matches |
| --- | --- |
| `sk-` | At least 6 token characters after the prefix. This covers OpenAI-style and OpenRouter-style keys (`sk-or-v1-` included). The run of token characters after that is masked too. |
| `ghp_`, `github_pat_`, `hf_`, `rpa_` | At least 12 token characters after the prefix. The rest of the token run is masked too. |
| Slack `xox` + an ASCII letter + `-` | At least 12 token characters after that. `xoxb-` is the usual form. Any ASCII letter in that fourth place counts. |
| `xosc7577_` | At least 12 token characters after the prefix. Each pane's own token for [resume reports](terminal.md#resume-reports). |
| AWS `AKIA` | Exactly 16 following ASCII upper-case letters or digits. Other AWS key shapes are not recognised. |
| `Authorization: Bearer ` | The prefix, case ignored, with those exact spaces, then at least one character from letters, digits and `-._~+/=`. The rest of that run is masked too. |
| Private-key blocks | A `BEGIN` line for `PRIVATE KEY`, `RSA PRIVATE KEY`, `EC PRIVATE KEY`, `DSA PRIVATE KEY`, `OPENSSH PRIVATE KEY` or `ENCRYPTED PRIVATE KEY`. Masking runs through the matching `END` line, or through the end of the text if the end line never comes. |

Shorter lookalikes are left as they are. `sk-abcde` is not masked. `ghp_` with fewer than 12 token characters after it is not masked.

## Values captured at startup

When the session server starts, it copies environment values whose names contain `KEY`, `TOKEN`, `SECRET`, `PASSWORD` or `PASSWD`, in any case, and whose value is at least 12 Unicode characters. Those exact values are masked wherever they appear.

A value set or changed after the server starts is not in that list, unless it also matches a shape above. A name that does not contain one of those words is not copied, however secret the value is. A non-UTF-8 name or value among the eligible entries makes masking unavailable: agent reads fail closed rather than return the text in the clear.

The server also registers its owner capability as a literal before any terminal is created, so that value is masked too. A cloud model's key is registered the same way when the server is about to use it, and stored AI sign-in tokens (ChatGPT, Anthropic, xAI) are registered at start and when refreshed, so from then on they are masked like any other literal. Until a locked or silent keyring has given the stored ones, everything masked waits or is refused; only your own live view goes on, with the secrets known so far hidden. See [Locked, or not answering](troubleshooting.md#locked-or-not-answering). See [What a model is sent](ai-features.md#what-is-sent).

## Limits of the policy

- At most 128 distinct literals, each at most 65,536 bytes. A further one is refused, and agent reads fail closed.
- A literal that contains `*` is refused in this star-for-byte mode, so a mask cannot line up with a neighbouring value and look like another secret. That refusal also fails closed.
- An empty literal, or a label that is not a short name of letters, digits and `_`, is refused the same way.
- Matching continues across chunks of output. A suffix that might still be a secret is held back until it resolves or the command finishes.
- Overlapping matches, and token runs with no separator, can hide more text than the secret alone.
- A known literal that itself contains a line break makes each display snapshot mask the whole history.

## Where it applies

**Agent reads.** Fixed-width masking applies to what an agent receives: command output, block views, screen text, history, event replay, task text, and transport error messages. MCP uses the same agent paths. An agent connection's transcript is masked. A prompt Boltty hands to an agent is masked first. When a JSON value is masked, fields whose names contain `token`, `capability` or `auth` are dropped, not starred.

**What you see.** The live display uses the same shapes, with one difference: a prefix that is not yet long enough to decide is shown as typed. A complete built-in header starts masking at once, even before the agent's minimum length, and a complete known literal stays masked. That exception is display only. It never reaches agent reads, copy or search.

The owner's display is masked from the start of the logical line that holds the first shown row, or from further up when a private-key block has begun and not ended. When a known literal holds a line break, the whole history is masked for that snapshot.

**Copy and search.** Copy, block copy and scrollback search use the strict rules, not the live-display exception. Search matches the masked text, not the raw cells.

**Blocks, questions and cards.** An open tool row in Blocks shows masked output. A hook question is masked before the bar or a card draws it. Desktop notification text is masked by the server before it is sent.

**Models.** The session server builds each Ask or help-panel request and masks it before it leaves. The question, the shell name, the folder, the branch, recent output and an attached block are all masked. The panel says how many secrets were hidden (`1 secret hidden from the model`, or `N secrets hidden from the model`). A cloud key is not part of that text: it is sent only to the endpoint it was stored for, after it has been registered so that later output masks it.

**Saved history.** Command text and stored output are masked before they are kept. Raw terminal text is not written to the history file. A command the masker changed is flagged, and lists of commands leave it out and only count it.

**Saved conversations.** Each pane's Ask and help-panel conversation is masked before it is written to disk (see [Saved conversations](ai-features.md#saved-conversations)). Keys and sign-in tokens are never written there.

**Saved output.** After a restart Boltty can bring back each pane's last output (see
[restore after a restart](terminal.md#restore-after-a-restart)). That output is masked with these rules before it is
written to disk, so a secret Boltty recognises never reaches the file. A secret it does not recognise is saved as it was
printed, like any other text. Keep **Saved lines per pane** at 0 if your output may hold such secrets.

## What is not masked

- Formats Boltty does not recognise, including short or lookalike prefixes.
- Secrets created after the server started, unless they match a built-in shape.
- Environment values that change after startup.
- A value a program encodes or rewrites before it prints it. Masking sees the bytes that were printed, not the value you stored.
- The terminal's own grid, which stays raw internally. What is shown, copied, searched and given to an agent is a masked projection of it.

Base64 used as a transport for agent output is not a way around this: those bytes are decoded, masked, then encoded again. That does not cover a secret a program printed already encoded.

If the policy is invalid, agent reads are refused. They are not returned in the clear.

<!-- sources: crates/boltty-mask/src/lib.rs (shapes, 128 literals, 65536 bytes, stars, environment_name), crates/boltty-core/src/masking.rs (startup capture, fixed-width, display exception, copy/search strict, base64 data), crates/boltty-api/src/lib.rs (owner capability literal), crates/boltty-core/src/agent.rs (add_mask_literal, mask_message), crates/boltty-core/src/ai_help.rs (model key literal, request masking), crates/boltty-core/src/ai_signin.rs (sign-in token masking), crates/boltty-core/src/ai_store.rs (saved conversations masked), crates/boltty-core/src/question.rs (question text masked), crates/boltty/src/pane/agent.rs (Blocks output), crates/boltty/src/main_window/agent_cards.rs (notification text), crates/boltty/src/main_window/help_panel.rs (secrets hidden), crates/boltty-core/src/history.rs (already masked, lists leave a masked command out) -->
