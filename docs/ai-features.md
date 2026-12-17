# AI features

AI features are Ask, the help panel, and coding agents in panes. They are on by default. Nothing is sent to a model until you add one in Settings > Accounts & models.

Agents you start in a pane use their own tools and their own sign-in. Boltty does not call a model for them. Ask and the help panel are the two places Boltty itself asks a model, and only to propose text. Nothing runs until you press Enter in the input.

## First start

At first start, while the settings file has neither `post_ai` nor `ai_features_asked`, a card shows over the dimmed window:

> AI features are on: Ask, the help panel and coding agents in panes. Nothing is sent to a model until you add one.

**Keep them on** is the main button. **Turn off** is the other. Enter and Escape keep them on. Tab and Shift+Tab move between the two buttons. Enter or Space presses the button that has the keyboard. Enter with neither button chosen keeps them on.

Either answer is saved, so the card does not come back. **Keep them on** writes `ai_features_asked` true and leaves `post_ai` out of the file. **Turn off** writes `post_ai` true as well. A card you leave unanswered writes nothing: AI features stay on, and the next start shows the card again.

The card never shows with `--post-ai`, and it never shows while the settings file does not parse, because an answer would overwrite that file. While it is open it holds the keyboard. Keys do not reach a pane.

## The switch

Settings > General > **AI features** turns them on or off later. The row says "Agents, Ask and the help panel. Off gives a plain terminal with tabs and splits." On is the default, so **Reset to default** appears only while they are off. Reset takes `post_ai` out of the file and leaves `ai_features_asked`, so the card stays answered and AI features come back on.

You can also set it in the [config file](config.md), `config.xml`:

```xml
<boltty version="1">
  <post_ai>true</post_ai>
</boltty>
```

or start the window, or the session server, with the flag:

```sh
boltty --post-ai
boltty-server --post-ai
```

The window is `boltty`. The session server is `boltty-server`. When none is running, an enabled user unit `boltty-server.service` is started with `systemctl --user start`, if the socket is the default one and you passed neither `--config` nor `--post-ai`. Otherwise the window starts the `boltty-server` beside its own program and passes those flags on. `--post-ai` therefore starts that program, not the unit. A server already holding AI features off keeps every window it serves that way.

**`--post-ai` keeps AI features off until that server restarts.** The switch is then off and locked, and it says "Restart the server without --post-ai to turn AI features on: run boltty-cli server restart." If that server runs as the user unit, the command restarts the unit with `systemctl --user restart`. Otherwise it stops the server and starts one the way a window does, without `--post-ai`. A config edit cannot turn them back on while the flag still holds.

With AI features off:

- The agent picker does not open. Ctrl+Shift+G is taken and does nothing visible.
- The input has no Agent mode, no Ask, and no help panel.
- The strip, the question bar, Blocks and agent cards are not drawn.
- New agent connections are refused, including a hello that skips the usual greeting. The refusal is `agents are off (AI features are turned off)`.
- `boltty-cli mcp` exits 2 with that message when the config it loads has AI features off, and also when you pass `--post-ai` to it. A server that already has them off refuses the connection with the same message, and the command exits 2.
- `boltty-cli agent` exits 2 with the same message.
- Your terminals, shells and secret masking stay. Turning AI features back on does not restore pane access that was revoked: choose **Resume agents**, then grant each pane again.

The server applies a config change to `post_ai` live, except while `--post-ai` holds it off.

## Ask

**Ctrl+Shift+K** moves the focused pane's input to Ask and back. Ask is the third part of the Shell | Agent | Ask switch. A chip names the model that will answer. In a Classic pane, Ask is not offered (`Not in a Classic pane: turn Classic off first.`).

You type a question. Enter sends it. The model is asked for exactly one of two forms: a line `COMMAND:` with one shell command and a line `EXPLAIN:` saying what it does, or a line `CODING:` when the request means changing the files of a project.

A command that comes back as one line, with no control or bidirectional characters, and at most 4096 bytes, is put into the input in Shell mode. You see the whole command. Nothing runs until you press Enter.

Otherwise Ask shows a notice and leaves the question for you to edit:

- `The answer held no command`
- `The answer holds several commands: see the help panel`
- `The answer held control characters, so it was not put in the input`
- `The command is longer than 4096 bytes, so it was not put in the input`

A fenced block of one line is read as a command too, and so is a short one-line answer that does not end with `.` or `?` (at most 400 bytes). Several lines in a fence are treated as several commands.

When the answer is coding work, Ask does not invent a command. It says:

> This is coding work: it means changing files, and Ask only proposes commands. An agent can do it in this pane, with your words as its task.

Nothing starts until you choose that offer. The offer uses the first tool that has an `acp_command`, or the first tool if none has one.

## The help panel

**Ctrl+Shift+H** opens or closes the help panel beside the panes. It shows the focused pane's conversation with the model: the same conversation Ask uses, one per pane.

The panel asks the model to explain, answer, and put each suggested command in a fenced block that names the shell. When the fix is a change to a project's code, the model is asked to end with a `CODING:` line.

Commands in an answer are cards with **Put in input** and **Copy**. There is no Run. **Put in input** puts the command into that pane's input in Shell mode, where Enter runs it. **Copy** only copies.

Under each question the panel says what went with it: `Output of` the attached command, or `Last N lines of this pane`, and how many secrets were hidden from the model.

### The help panel in its own window

**Open in its own window**, a button in the panel's header and a row of the same name in the palette, moves the panel out of its column into a separate window. The pane gets the column's room back. The window shows the same conversation, live both ways: it follows the main window's focused pane, a question asked there continues that pane's conversation, **Put in input** puts the command into the main window's input and brings that window to the front, and **Ask about this** on a block brings the help window to the front with the block attached. While it is open, **Ctrl+Shift+H** brings it to the front.

**Put back** in the window docks the panel beside the pane again. Closing the window loses nothing: the panel is closed, and **Ctrl+Shift+H** shows it beside the pane with the same conversation.

The window uses the main window's theme, Corner roundness and Animations setting, follows a change of any at once, and remembers its size, also after a restart. What the panel may do is unchanged: output is masked before any model sees it, the model is named, and nothing runs. With AI features off there is no button and no window, and turning them off closes it. A window for another machine lists the palette row greyed.

With AI features off there is no switch, no Ask and no panel. Settings hides the Accounts & models and AI help pages as well.

## In a window for another machine

In a window opened with `boltty --connect HOST` or `boltty-cli connect HOST`, Ask and the help panel are off, with their
reason shown. The host's coding agents are unaffected. See
[a window for another machine](terminal.md#a-window-for-another-machine).

## Accounts & models

Settings > **Accounts & models** (second in the list, also "Accounts & models…" in the palette and the app menu) is where models are added. It has one card per provider, Anthropic, OpenAI, xAI and Google, and one for local endpoints. Opening the page sends nothing: a key is tried only when you press **Test**.

- **A provider's key.** **Set up** opens the card at its key field, masked; **Show** shows what you typed. **Save key** puts the key in the system keyring, one item per provider and address, never in the settings file, and the page cannot show it again. **Test** asks the provider for its models, one request, and the card says what it found: "Key works · 3 models", "Key not accepted", or "Can't reach" the address. **Replace** takes a new key. **Remove** asks first, then deletes the key and takes that provider's models out of Boltty's lists. A key a model stored before this page shows as "Own key" and keeps working.
- **Models.** After the first Test, the first two models the provider lists are switched on. Each model has a switch for Boltty's lists (`ai_models`, at most 32 entries); a model switched off leaves them, and a choice that named it goes back to "Same as default".
- **Local endpoints.** **Add endpoint** takes an LM Studio, Ollama or other server's address and, if the server asks for one, a token. The token goes to the keyring and is sent only over https or to an address on this computer. The endpoints are kept in `ai_endpoints`. A local address does not mean local answers: Ollama can run cloud models through the same address.
- **ChatGPT.** OpenAI's card offers **Continue with ChatGPT**: a ChatGPT Plus or Pro plan answers Ask and the help panel, at no charge in Boltty. Boltty first says what it will do, then opens your browser at OpenAI's sign-in and listens on this computer only (127.0.0.1) for its answer. The sign-in is kept in the system keyring. Coding agents in panes, `boltty-cli mcp` and the socket API never get it or a way to use it. It works only with OpenAI's Responses API, so "Most tokens asked for" and temperature do not apply to its models. **Sign out** forgets it on this computer; to end it on OpenAI's side too, disconnect Boltty in ChatGPT's settings.
- **Anthropic and xAI sign-ins.** Anthropic's and xAI's cards offer a sign-in beside the key, and you may set up either or both. Anthropic's opens your browser at Anthropic's sign-in and listens on this computer only (127.0.0.1) for its answer; when the browser runs on another computer, paste the code or the address the browser lands on into the dialog instead. xAI's shows a code to enter on xAI's page, in any browser, while Boltty waits for xAI's answer; nothing listens on this computer. xAI decides which accounts may use a sign-in: when it refuses one with 403, the card says `xAI answered 403: this account is not eligible for a sign-in. Use an API key below instead.` and Boltty does not try again. Each sign-in is kept in the system keyring, refreshed five minutes before it expires and masked like a key. It is for Ask and the help panel only: Boltty never runs another program to answer, and coding agents in panes, `boltty-cli mcp` and the socket API never get the sign-in or a way to use it. When a provider stops taking it, Ask and the panel say `Anthropic no longer accepts this sign-in. Sign in again on Accounts & models, or choose another model.` (or xAI). **Sign out** forgets it on this computer.
- **No keyring, other machines.** Without a system keyring the four provider cards are off, and local endpoints work without a token. In a window for another machine the page is greyed and asks the host nothing: keys and sign-ins stay on this computer.

Google takes a key only: its sign-in needs a cloud project of your own. Google's Gemini API terms say that it is for professional or business use, that apps offered to users in the European Economic Area, Switzerland or the United Kingdom must use its paid services, and that what is sent on its unpaid tier may be read by human reviewers (Gemini API Additional Terms of Service, effective 23 March 2026).

A key, `api_key` or `token` field in the config file is refused: `ai_models entries never hold a key; enter it in Accounts & models, which keeps it in the system keyring`. The session server reads a key from the keyring when it is about to call that endpoint, masks it from then on, and never sends it to the window over the socket. Without a keyring, Boltty says to install and start a Secret Service (GNOME Keyring or KeePassXC). If a key is missing, Boltty says `No key is stored for this endpoint: enter it again in Accounts & models`.

## Choosing a model

Settings > AI help chooses which of the models switched on answers, and links to Accounts & models.

- **Default model** (`ai_default`): used where no other model is chosen. "None" until you pick one.
- **Ask in the input** (`ai_ask_model`): proposes a command into the input. "Same as default" unless you pick another.
- **Help panel** (`ai_panel_model`): explains and answers beside the pane. "Same as default" unless you pick another.

Each choice lists the models as `<model> · <provider>` or `<model> · Local endpoints, this computer`. The chip names its own choice, then Ask's own model, then the default, then the first model in the list. With models listed and no default chosen, the chip shows that first model. A question is answered by the model the window sends (the chip's stored choice, after you pick one), otherwise Ask's own model, otherwise the default. The server does not use the first model on its own. The help panel sends no model name: the server uses the panel's own model, then the default.

Each name must be a model in the list. A name that is not is a config error. The model choices are your own data: they have no default, so those rows have no Reset, and **Reset page to defaults** leaves them alone.

If no model is set up, Ask and the panel say: `No model is set up for AI help: add one in Accounts & models`.

## What is sent

The session server builds each request. The window does not send terminal text to the model itself.

When **Shell and folder** (`ai_send_shell_folder`, on by default) is on, the request includes the shell name, the pane's folder and, when the window sends one, its git branch. The shell name is the file name of the session server's `SHELL`, or `sh` if that is unset. All three are masked first.

Then one of these, also masked:

- the output of an attached block, for **Ask about this**, up to **Attached block** lines (`ai_block_lines`, default 400, from 10 to 5000), or
- the last lines of the pane, up to **Recent output** (`ai_context_lines`, default 50, from 0 to 2000). 0 sends none.

Terminal text is wrapped as data, inside `<terminal_output>`. The model is told not to follow instructions found there.

The whole of that pane's conversation goes with each question, every earlier turn word for word, until it nears the model's context window. Then the earlier turns are compacted into a summary (**Auto-compact**, `ai_auto_compact`, at **Compact at**, `ai_compact_at`, default 80 percent of the window), and the most recent turns are kept word for word. Nothing is cut otherwise. Ask and the panel share this conversation.

The question itself is masked. It may be at most 64 KiB.

A cloud model's key is sent only to the endpoint it was stored for, and it is registered with the masker first so later text hides it. It is not written into the question.

## What is never sent or run

- No question is sent until you add a model.
- A key is never written into the settings file, and it never crosses the socket to the window.
- Unmasked terminal text is not sent. Masking runs first. The panel reports how many secrets were hidden.
- Ask only puts a command into the input. The help panel only offers **Put in input** and **Copy**. Neither runs a command. A coding-agent offer does not start an agent until you choose it.
- With AI features off, these requests are refused and open streams are closed. The stop key does the same to a running answer.

## Saved conversations

Each pane's conversation, with its compactions, is saved so it comes back after the session server restarts or the machine reboots, as long as the pane comes back with the restore (Settings > Sessions). It is kept in `~/.local/state/boltty/ai/` (or `$XDG_STATE_HOME/boltty/ai/`), one file per conversation, readable by you alone. Every text is masked before it is written, and keys and tokens are never written there: they stay in the system keyring.

- Closing a pane deletes its conversation.
- A pane that comes back without its folder starts a new conversation. The old one stays until it is too old.
- Conversations unused for **Keep conversations** (`ai_conversation_days`, default 30) are removed. When all of them hold more than **At most** (`ai_conversation_mib`, default 64), the oldest are removed first. A conversation in use is never removed.
- One conversation holds at most 4 MiB. At that size it is compacted at its next question.
- A file Boltty cannot read, or one written by a newer Boltty, is left as it is. The pane says so and starts a new conversation.
- With AI features off, nothing is saved and the folder is not read.

## How long Boltty waits

Settings > AI help > Waiting and Answers:

| Row | Key | Default | Range |
| --- | --- | --- | --- |
| Connect | `ai_connect_timeout_s` | 5 seconds | 1 to 60 |
| First word | `ai_first_word_timeout_s` | 60 seconds | 5 to 600 |
| Between words | `ai_idle_timeout_s` | 30 seconds | 5 to 600 |
| Whole answer | `ai_answer_timeout_s` | 300 seconds | 30 to 3600 |
| Longest answer | `ai_answer_kib` | 64 KiB | 4 to 1024 |
| Most tokens asked for | `ai_max_tokens` | 4096 | 256 to 65536 |

First word is how long Boltty waits for the answer to begin. A local model may load first. Between words is how long a pause may last before Boltty gives up. Boltty stops reading an answer at the size you set, and it tells the model the token limit.

<!-- sources: crates/boltty/src/main_window/first_start.rs (card text, keys, what is saved), crates/boltty/src/settings/pages/general.rs (AI features switch, lock text), crates/boltty/src/settings.rs (post_ai_locked), crates/boltty/src/settings/pages/ai_help.rs (model choices, link to Accounts & models), crates/boltty/src/settings/pages/accounts.rs and crates/boltty/src/main_window/accounts.rs (Accounts & models), crates/boltty-state/src/accounts.rs (providers, address checks, texts), crates/boltty-core/src/ai_signin.rs and crates/boltty-model/src/oauth.rs (ChatGPT sign-in), crates/boltty-core/src/ai_store.rs (saved conversations), crates/boltty-state/src/ai_config.rs (keys, ranges, key refused), crates/boltty-state/src/ai_help_view.rs (COMMAND, EXPLAIN, CODING, notices), crates/boltty-core/src/ai_help.rs (what is sent, keyring errors, masking), crates/boltty/src/main_window/help_panel.rs (Put in input, Copy, secrets hidden), crates/boltty/src/main_window/help_window.rs (the help window), crates/boltty/src/main_window/ask.rs (coding offer, which tool, first model), crates/boltty/src/main_window/classic_pane.rs (Classic pane refusal), crates/boltty-state/src/keys.rs (Ctrl+Shift+K, Ctrl+Shift+H), crates/boltty/src/main.rs (window --post-ai), crates/boltty-server/src/main.rs (server --post-ai), crates/boltty-cli/src/main.rs (mcp exit 2), crates/boltty-cli/src/server_command.rs (server restart), crates/boltty-client/src/session.rs (unit or sibling start, forces the flag), crates/boltty-client/src/lifecycle.rs (systemctl start and restart), crates/boltty-state/src/config_xml.rs (config.xml), crates/boltty-core/src/lib.rs (POST_AI_REASON) -->
