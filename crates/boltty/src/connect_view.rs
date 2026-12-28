//! A window for a host while ssh signs in (`boltty --connect HOST`).
//!
//! The window opens at once and says "Connecting to HOST"; Cancel ends ssh and closes it. ssh runs with Boltty as its
//! askpass program (`boltty_client::askpass`), so each question it has (a password, a key's passphrase, an unknown
//! host key) opens here as a dialog under "ssh to HOST asks:", with ssh's own text as plain text. An answer goes to ssh
//! and nowhere else: it is hidden while typed (Show turns it visible), never written to the control record, and
//! dropped once sent. A new host key starts on Cancel, and Enter and Esc cancel; only a click on Connect (or Space on
//! it) answers yes. When ssh fails, the dialog says why with ssh's text ([`boltty_client::remote::failure`]): one
//! attempt, then Try again or Close. Once the host's session server answers, the main window takes this one's place.
//!
//! The same view serves Reconnect in a remote window whose link was lost: drawn over that window, it hands the new
//! link back to it, and Cancel or Close only closes the dialog.
//!
//! In the control record the question is screen `ssh-dialog` {title, text, secret_shown}; the other dialogs are
//! screen `remote-dialog` {title, text}, plus `line` when the dialog has one and `commands` in the no-server dialog.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicI32, Ordering},
        mpsc,
    },
};

use boltty_client::{
    askpass::{self, Kind as AskKind, Prompt},
    remote::{self, ConnectError, Failure},
};
use boltty_state::{field_paste::LINE, line_field::LineField, themes::Colors};
use gpui::{
    AnyElement, ClipboardItem, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, Styled, Task, WeakEntity, Window, div, px,
};
use serde_json::{Map, json};

use crate::{
    Prepared,
    control_look::paint,
    control_record::RoundedSurface,
    controls::{Control, Group, Kind, Kit, interface_font},
    main_window::{MainWindow, Remote},
    text_field::{Look, Tell, TextField, Told},
    tokens as t,
};

/// The screen of ssh's questions, and of the other dialogs, in the control record.
pub(crate) const SSH_SCREEN: &str = "ssh-dialog";
pub(crate) const DIALOG_SCREEN: &str = "remote-dialog";
/// The dialog's buttons: one group, so the arrow keys step between them.
const BUTTONS: Group = Group::horizontal("remote-dialog-buttons");
/// Control ids, from here.
const IDS: u32 = 9700;
const CARD_WIDTH: f32 = 460.0;

/// What the window shows.
enum State {
    /// ssh is signing in.
    Connecting,
    /// ssh asks: its question, the answer typed so far and whether it is shown.
    Asking {
        prompt: Prompt,
        typed: TextField,
        /// Why the last paste was refused.
        refused: Option<String>,
        shown: bool,
    },
    /// The attempt failed.
    Failed(Failure),
}

/// What a connection that came about goes to.
pub(crate) enum Then {
    /// A new window: the main window is made from these and takes the connect view's place.
    NewWindow {
        prepared: Box<Prepared>,
        socket: PathBuf,
    },
    /// A remote window that lost its link and asked to reconnect.
    Back(WeakEntity<MainWindow>),
}

/// The window's root until the host's server answers, or the reconnect dialog over a remote window.
pub(crate) struct ConnectView {
    host: String,
    /// Where the connection goes; taken when it is used.
    then: Option<Then>,
    /// Drawn over a remote window (Reconnect) rather than as a window's root.
    over_window: bool,
    kit: Kit,
    colors: Colors,
    state: State,
    /// The keyboard's place for the answer field.
    field: FocusHandle,
    /// The askpass server of the attempt under way (it stops when dropped).
    askpass: Option<askpass::Server>,
    /// Where the answer to ssh's open question goes.
    reply: Option<mpsc::Sender<Option<String>>>,
    /// The pid of the attempt's ssh, once it runs (0 before).
    ssh_pid: Arc<AtomicI32>,
    /// Which attempt is the current one; a result of an older one (cancelled, tried again) is dropped.
    attempt: u64,
    /// The dialog's buttons take the keyboard after its next frame.
    focus_wanted: bool,
    _tasks: Vec<Task<()>>,
}

/// The install commands the no-server dialog shows and copies (mockup "No server there"): the release's static
/// archive, unpacked into the user's own folder with no root, as docs/sessions.md "Install it there" does it.
fn install_commands(host: &str, old: bool) -> String {
    if old {
        // The planted fault: the text before the static archive, which named an archive no release ships.
        return format!(
            "# on {host}, as your own user\nmkdir -p ~/.local/bin\ntar -xzf boltty-server-{}-x86_64.tar.gz -C \
             ~/.local/bin\nloginctl enable-linger   # optional: start it with the machine\nsystemctl --user enable \
             --now boltty-server",
            boltty_client::BUILD_VERSION
        );
    }
    install_commands_for(host, boltty_client::BUILD_VERSION, boltty_client::RELEASE_VERSION)
}

/// [`install_commands`] for a window of `version`, whose downloadable programs are those of `release` (the same
/// number for a release; for a development build, the release it builds on, since it has no archive of its own).
/// The URLs are written out whole, so the text works pasted into any bash on the host.
fn install_commands_for(host: &str, version: &str, release: &str) -> String {
    // The host and version end up in comment lines; a control character in them must not end the comment.
    let plain = |text: &str| -> String { text.chars().filter(|c| !c.is_control()).collect() };
    let base = format!("https://github.com/servorra/boltty/releases/download/v{release}");
    let folder = format!("boltty-server-{release}-x86_64-linux-static");
    let mut lines = vec![format!("# on {}, in bash, as your own user (needs curl and zstd)", plain(host))];
    if version != release {
        lines.push(format!(
            "# Boltty {} is a development build: these are the programs of {release}, the release it builds on",
            plain(version)
        ));
    }
    lines.extend([
        format!("curl -fLO {base}/{folder}.tar.zst"),
        format!("curl -fLO {base}/SHA256SUMS"),
        "sha256sum -c --ignore-missing SHA256SUMS".to_string(),
        format!("tar --zstd -xf {folder}.tar.zst"),
        "mkdir -p ~/.local/bin".to_string(),
        format!("install {folder}/boltty-{{server,cli}} ~/.local/bin/"),
    ]);
    lines.join("\n")
}

impl ConnectView {
    /// A new window's root: `boltty --connect HOST`.
    pub(crate) fn new(
        host: String,
        prepared: Prepared,
        socket: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (colors, motion) = prepared.look();
        let kit = Kit::new(prepared.record().clone(), colors.clone(), motion);
        // The window manager's close ends the attempt with the window.
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = weak.update(cx, |this, cx| this.leave(cx));
            true
        });
        crate::window_frame::watch(window);
        Self::with(
            host,
            Then::NewWindow {
                prepared: Box::new(prepared),
                socket,
            },
            false,
            kit,
            colors,
            window,
            cx,
        )
    }

    /// The reconnect dialog over the remote window `main`, which draws it with its own record and colours.
    pub(crate) fn reconnect(
        host: String,
        main: WeakEntity<MainWindow>,
        kit: Kit,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with(host, Then::Back(main), true, kit, colors, window, cx)
    }

    fn with(
        host: String,
        then: Then,
        over_window: bool,
        kit: Kit,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            host,
            then: Some(then),
            over_window,
            kit,
            colors,
            state: State::Connecting,
            field: cx.focus_handle(),
            askpass: None,
            reply: None,
            ssh_pid: Arc::new(AtomicI32::new(0)),
            attempt: 0,
            focus_wanted: true,
            _tasks: Vec::new(),
        };
        this.start(window, cx);
        this
    }

    /// Starts an attempt: an askpass server for its questions, then ssh, in the background.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.attempt += 1;
        let attempt = self.attempt;
        self.state = State::Connecting;
        self.focus_wanted = true;
        self.reply = None;
        self.ssh_pid = Arc::new(AtomicI32::new(0));
        let (questions, asked) =
            async_channel::unbounded::<(Prompt, mpsc::Sender<Option<String>>)>();
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from);
        let program = boltty_client::programs::window();
        let server = runtime.zip(program.ok()).and_then(|(runtime, program)| {
            askpass::Server::start(&runtime, self.ssh_pid.clone(), move |prompt| {
                let (reply, answer) = mpsc::channel();
                questions.send_blocking((prompt, reply)).ok()?;
                answer.recv().ok().flatten()
            })
            .ok()
            .map(|server| (server.ssh_env(&program), server))
        });
        let (env, server) = match server {
            Some((env, server)) => (env, Some(server)),
            None => (Vec::new(), None),
        };
        self.askpass = server;
        let questions_task = cx.spawn_in(window, async move |this, cx| {
            while let Ok((prompt, reply)) = asked.recv().await {
                let shown = this.update_in(cx, |this, window, cx| {
                    if this.attempt != attempt {
                        return;
                    }
                    this.reply = Some(reply);
                    this.state = State::Asking {
                        prompt,
                        typed: TextField::new(LineField::new(LINE).secret()),
                        refused: None,
                        shown: false,
                    };
                    this.focus_wanted = true;
                    window.activate();
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
        });
        let host = self.host.clone();
        let pid = self.ssh_pid.clone();
        let connect_task = cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    remote::connect_with(&host, &env, |spawned| {
                        pid.store(i32::try_from(spawned).unwrap_or(0), Ordering::Release);
                    })
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.attempt == attempt {
                    this.connected(result, window, cx);
                }
            });
        });
        self._tasks = vec![questions_task, connect_task];
        cx.notify();
    }

    /// The attempt's end: the main window takes this one's place, or the dialog says why not.
    fn connected(
        &mut self,
        result: Result<(Arc<boltty_api::lanes::Lanes>, boltty_api::Client), ConnectError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.askpass = None;
        self.reply = None;
        let failure = match result {
            Ok((lanes, client)) => {
                // A server that will not talk to this window says so; one that lacks something gets a banner.
                let hello = client.exchange(3, "hello", &json!({})).unwrap_or_default();
                let older = match remote::fit(&self.host, &hello, boltty_client::BUILD_VERSION) {
                    remote::Fit::TooNew { title, text } if !self.kit.record().faults().is("newer-talks") => {
                        drop(client);
                        drop(lanes);
                        self.state = State::Failed(Failure { title, text, line: None, retry: false });
                        self.focus_wanted = true;
                        cx.notify();
                        return;
                    }
                    remote::Fit::Older(line) if !self.kit.record().faults().is("older-not-said") => Some(line),
                    _ => None,
                };
                let remote = Remote {
                    host: self.host.clone(),
                    lanes,
                    older,
                };
                let (prepared, socket) = match self.then.take() {
                    Some(Then::NewWindow { prepared, socket }) => (prepared, socket),
                    Some(Then::Back(main)) => {
                        let _ =
                            main.update(cx, |main, cx| main.link_back(remote, client, window, cx));
                        return;
                    }
                    None => return,
                };
                match crate::finish(*prepared, client, socket, Some(remote)) {
                    Ok(setup) => {
                        window.replace_root(cx, |window, cx| MainWindow::new(setup, window, cx));
                        return;
                    }
                    // The prepared settings went into the attempt; a second one needs a new window.
                    Err(why) => Failure {
                        title: format!("Could not connect to {}", self.host),
                        text: why,
                        line: None,
                        retry: false,
                    },
                }
            }
            Err(ConnectError::Setup(why)) => Failure {
                title: format!("Could not connect to {}", self.host),
                text: why,
                line: None,
                retry: true,
            },
            Err(ConnectError::Ssh(start)) => {
                let failure = remote::failure(&self.host, &start);
                // The planted fault `missing-said-generic` says no server on the host as any other failure.
                if self.kit.record().faults().is("missing-said-generic")
                    && failure.title.starts_with("There is no ")
                {
                    Failure {
                        title: format!("Could not connect to {}", self.host),
                        text: start.reason.clone(),
                        line: None,
                        retry: true,
                    }
                } else {
                    failure
                }
            }
        };
        // Over a remote window the banner already says the link is lost: a failed Reconnect closes its dialog and
        // says why in the status line, and the quiet tries go on.
        if let Some(Then::Back(main)) = &self.then {
            let said = match &failure.line {
                Some(line) => format!(
                    "{}: {} {line}",
                    failure.title,
                    failure.text.replace('\n', " ")
                ),
                None => format!("{}: {}", failure.title, failure.text.replace('\n', " ")),
            };
            let _ = main.update(cx, |main, cx| main.reconnect_failed(said, cx));
            return;
        }
        self.state = State::Failed(failure);
        self.focus_wanted = true;
        cx.notify();
    }

    /// Ends the attempt: the question is answered with nothing and ssh is stopped.
    fn stop_ssh(&mut self) {
        if let Some(reply) = self.reply.take() {
            let _ = reply.send(None);
        }
        self.askpass = None;
        let pid = self.ssh_pid.load(Ordering::Acquire);
        // The planted fault `cancel-leaves-ssh` leaves it running.
        if pid > 0 && !self.kit.record().faults().is("cancel-leaves-ssh") {
            // SAFETY: kill has no memory effects; the pid is the ssh this window started.
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
        self.attempt += 1;
    }

    /// Cancel while connecting, or Close: ssh ends, and so does the window (this process has no other), or over a
    /// remote window only the dialog.
    fn leave(&mut self, cx: &mut Context<Self>) {
        self.stop_ssh();
        match &self.then {
            Some(Then::Back(main)) => {
                let _ = main.update(cx, |main, cx| main.reconnect_closed(cx));
            }
            _ => cx.quit(),
        }
    }

    /// The question's answer goes to ssh; the window waits for the next question or the server.
    fn answer(&mut self, yes: bool, cx: &mut Context<Self>) {
        let State::Asking { prompt, typed, .. } = &mut self.state else {
            return;
        };
        let answer = match (&prompt.kind, yes) {
            (_, false) => None,
            (AskKind::HostKey, true) => Some("yes".to_owned()),
            (_, true) => {
                let answer = typed.text();
                typed.set("");
                Some(answer)
            }
        };
        let cancelled = answer.is_none();
        if let Some(reply) = self.reply.take() {
            let _ = reply.send(answer);
        }
        // A cancelled question ends the attempt as ssh does; its failure follows from ssh.
        self.state = State::Connecting;
        if !cancelled {
            self.focus_wanted = true;
        }
        cx.notify();
    }

    fn try_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(&self.state, State::Failed(failure) if failure.retry) {
            self.start(window, cx);
        }
    }

    /// What was done to the answer: a refused paste is said under it, until the next change.
    fn answer_told(&mut self, told: Told, cx: &mut Context<Self>) {
        if let State::Asking { refused, .. } = &mut self.state {
            *refused = match told {
                Told::Refused(why) => Some(why),
                Told::Changed | Told::Moved => None,
            };
        }
        cx.notify();
    }

    /// Keys: in a question, typed characters go to the answer, Enter answers (cancels a host key) and Esc cancels;
    /// while a button has the keyboard, Enter, Space, Tab and the arrows are its own.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        // The planted fault `field-drops-space`, as in the window's own fields.
        if key == "space" && self.kit.record().faults().is("field-drops-space") {
            cx.stop_propagation();
            return;
        }
        let screen = if matches!(self.state, State::Asking { .. }) {
            SSH_SCREEN
        } else {
            DIALOG_SCREEN
        };
        let on_button = self.kit.group_has_focus(screen, BUTTONS, window);
        if on_button
            && matches!(
                key,
                "enter" | "space" | "tab" | "left" | "right" | "up" | "down"
            )
        {
            return;
        }
        cx.stop_propagation();
        match (&mut self.state, key) {
            (State::Asking { .. }, "escape") => self.answer(false, cx),
            (State::Asking { prompt, .. }, "enter") => {
                let yes = prompt.kind != AskKind::HostKey;
                self.answer(yes, cx);
            }
            (State::Asking { prompt, typed, .. }, _) if prompt.kind != AskKind::HostKey && key != "tab" => {
                if let Some(told) = typed.clone().key(event, cx) {
                    self.answer_told(told, cx);
                }
            }
            (State::Asking { .. }, "tab") => self.kit.focus_first(screen, BUTTONS, window, cx),
            (State::Connecting, "escape" | "enter") => self.leave(cx),
            (State::Failed(_), "escape") => self.leave(cx),
            (State::Failed(failure), "enter") => {
                if failure.retry {
                    self.try_again(window, cx);
                } else {
                    self.leave(cx);
                }
            }
            (State::Connecting | State::Failed(_), "tab") => {
                self.kit.focus_first(screen, BUTTONS, window, cx)
            }
            _ => {}
        }
    }

    /// The screen the dialog is recorded as: ssh's question, or the other dialogs.
    fn screen(&self) -> &'static str {
        if matches!(self.state, State::Asking { .. }) {
            SSH_SCREEN
        } else {
            DIALOG_SCREEN
        }
    }

    fn button(
        &self,
        index: u32,
        (label, primary): (&'static str, bool),
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let screen = self.screen();
        let entity = cx.entity();
        let action = Arc::new(action);
        let mut control = Control::new(Kind::Button, IDS + index, label)
            .group(BUTTONS)
            .on_click(move |window, cx| {
                let action = action.clone();
                entity.update(cx, |this, cx| action(this, window, cx));
            });
        if primary {
            control = control.primary();
        }
        self.kit.build(screen, control, window, cx)
    }

    /// The dialog: title, text, an answer field for a secret, a note and the buttons.
    fn card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let host = self.host.clone();
        let colors = self.colors.clone();
        let record = self.kit.record().clone();
        let muted = paint(colors.muted_foreground, 1.0);
        let mut card = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_8))
            .p(px(t::SPACE_16))
            .w(px(CARD_WIDTH))
            .max_w_full()
            .bg(paint(colors.card, 1.0))
            .border_1()
            .border_color(paint(colors.border, 1.0))
            .rounded_surface(&record, "remote-dialog", t::RADIUS_LARGE)
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .text_color(paint(colors.foreground, 1.0));
        let heading = |text: String| {
            div()
                .font_weight(FontWeight(f32::from(t::WEIGHT_DIALOG_TITLE)))
                .text_size(px(t::TEXT_TITLE))
                .child(text)
        };
        let mono = |text: String| {
            div()
                .font_family(crate::tokens::TERMINAL_FONT_FAMILY)
                .whitespace_normal()
                .child(text)
        };
        let mut buttons = div()
            .flex()
            .justify_end()
            .gap(px(t::SPACE_8))
            .pt(px(t::SPACE_4));
        let mut fields = Map::new();
        let screen;
        match &self.state {
            State::Connecting => {
                screen = DIALOG_SCREEN;
                let title = format!("Connecting to {host}");
                let text = "ssh is signing in. A question from ssh opens here.".to_owned();
                fields.insert("title".into(), json!(title));
                fields.insert("text".into(), json!(text));
                card = card
                    .child(heading(title))
                    .child(div().text_color(muted).child(text));
                buttons = buttons.child(self.button(
                    0,
                    ("Cancel", true),
                    |this, _, cx| this.leave(cx),
                    window,
                    cx,
                ));
            }
            State::Asking {
                prompt,
                typed,
                shown,
                refused,
            } => {
                screen = SSH_SCREEN;
                let title = format!("ssh to {host} asks:");
                fields.insert("title".into(), json!(title));
                fields.insert("text".into(), json!(prompt.text));
                card = card.child(heading(title)).child(mono(prompt.text.clone()));
                let host_key = prompt.kind == AskKind::HostKey;
                if host_key {
                    card = card.child(div().text_color(muted).child(
                        "Check the fingerprint against one you got another way. On the host it is printed by \
                         ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub .",
                    ));
                    buttons = buttons
                        .child(self.button(
                            1,
                            ("Cancel", true),
                            |this, _, cx| this.answer(false, cx),
                            window,
                            cx,
                        ))
                        .child(self.button(
                            2,
                            ("Connect", false),
                            |this, _, cx| this.answer(true, cx),
                            window,
                            cx,
                        ));
                } else {
                    fields.insert("secret_shown".into(), json!(shown));
                    // The record never holds the answer: hidden, it shows the mask; shown, its length in the mask.
                    // The planted fault `answer-shown` draws and records the answer as typed.
                    let bare = self.kit.record().faults().is("answer-shown");
                    let look = Look {
                        hidden: !(*shown || bare),
                        record_hidden: Some(!bare),
                        ..Look::new("ssh", screen, Some(IDS + 10), &colors, &record)
                    }
                    .typed_with(Some(self.field.clone()));
                    let this = cx.entity().downgrade();
                    let tell: Tell = std::rc::Rc::new(move |told, _, cx| {
                        let _ = this.update(cx, |this, cx| this.answer_told(told, cx));
                    });
                    let field = Control::new(Kind::Field, IDS + 10, "Answer").focus(self.field.clone());
                    let field = typed.clone().into_control(field, look, tell);
                    let entity = cx.entity();
                    let toggle =
                        Control::new(Kind::Button, IDS + 11, if *shown { "Hide" } else { "Show" })
                            .on_click(move |_, cx| {
                                entity.update(cx, |this, cx| {
                                    if let State::Asking { shown, .. } = &mut this.state {
                                        *shown = !*shown;
                                    }
                                    cx.notify();
                                });
                            });
                    card = card.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(t::SPACE_8))
                            .child(
                                div()
                                    .flex_1()
                                    .child(self.kit.build(screen, field, window, cx)),
                            )
                            .child(self.kit.build(screen, toggle, window, cx)),
                    );
                    if let Some(why) = refused {
                        fields.insert("refused".into(), json!(why));
                        card = card.child(div().text_color(paint(colors.err, 1.0)).child(why.clone()));
                    }
                    let note = if prompt.kind == AskKind::Passphrase {
                        "The key is on this computer. The passphrase is not stored; your ssh agent can keep the key \
                         unlocked if you want that."
                    } else {
                        "Boltty passes your answer to ssh and keeps nothing."
                    };
                    card = card.child(div().text_color(muted).child(note));
                    buttons = buttons
                        .child(self.button(
                            1,
                            ("Cancel", false),
                            |this, _, cx| this.answer(false, cx),
                            window,
                            cx,
                        ))
                        .child(self.button(
                            3,
                            ("OK", true),
                            |this, _, cx| this.answer(true, cx),
                            window,
                            cx,
                        ));
                }
            }
            State::Failed(failure) => {
                screen = DIALOG_SCREEN;
                fields.insert("title".into(), json!(failure.title));
                fields.insert("text".into(), json!(failure.text));
                card = card.child(heading(failure.title.clone()));
                let missing = failure.title.starts_with("There is no boltty-server on ");
                card = card.child(div().whitespace_normal().child(failure.text.clone()));
                if let Some(line) = &failure.line {
                    fields.insert("line".into(), json!(line));
                    card = card.child(div().text_color(muted).child(line.clone()));
                }
                if missing {
                    let commands = install_commands(&host, self.kit.record().faults().is("install-old-commands"));
                    fields.insert("commands".into(), json!(commands));
                    card = card.child(
                        div()
                            .p(px(t::SPACE_8))
                            .bg(paint(colors.background, 1.0))
                            .child(mono(commands.clone())),
                    );
                    buttons = buttons.child(self.button(
                        4,
                        ("Copy commands", false),
                        move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(commands.clone()))
                        },
                        window,
                        cx,
                    ));
                }
                let retry = failure.retry;
                buttons = buttons.child(self.button(
                    5,
                    ("Close", !retry),
                    |this, _, cx| this.leave(cx),
                    window,
                    cx,
                ));
                if retry {
                    buttons = buttons.child(self.button(
                        6,
                        ("Try again", true),
                        |this, window, cx| this.try_again(window, cx),
                        window,
                        cx,
                    ));
                }
            }
        }
        card = card.child(buttons);
        record.set_screen_fields(screen, fields.clone());
        card.child(record.landmark_with_fields(screen, 0, fields))
            .into_any_element()
    }

    /// Before a frame: gives the keyboard to the dialog's first place (the answer field, or its default button).
    fn focus_frame(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.focus_wanted {
            return;
        }
        self.focus_wanted = false;
        let secret =
            matches!(&self.state, State::Asking { prompt, .. } if prompt.kind != AskKind::HostKey);
        let screen = if matches!(self.state, State::Asking { .. }) {
            SSH_SCREEN
        } else {
            DIALOG_SCREEN
        };
        let field = self.field.clone();
        cx.defer_in(window, move |this, window, cx| {
            if secret {
                window.focus(&field, cx);
            } else {
                // The default is the first primary button: Cancel while connecting or for a host key, else the last.
                let failed_retry = matches!(&this.state, State::Failed(failure) if failure.retry);
                let missing = matches!(&this.state, State::Failed(failure) if failure.title.starts_with("There is no"));
                let index = match (failed_retry, missing) {
                    (true, true) => 2,
                    (true, false) => 1,
                    (false, true) => 1,
                    (false, false) => 0,
                };
                this.kit.focus_in_group(screen, BUTTONS, index, window, cx);
            }
        });
    }
}

impl Render for ConnectView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Over a remote window, that window's frame holds the record's frame: only this view's own controls start.
        if self.over_window {
            self.kit.begin_own_frame();
        } else {
            self.kit.begin_frame();
            t::set_scale(window.scale_factor());
        }
        self.focus_frame(window, cx);
        let card = self.card(window, cx);
        let view = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .font_family(interface_font())
            .capture_key_down(cx.listener(Self::key))
            .on_key_down(|event, _, _| crate::whole_text::key_untaken(event))
            .child(crate::whole_text::handler())
            .child(card);
        if self.over_window {
            crate::popover::keeps_mouse(view)
                .absolute()
                .inset_0()
                .bg(paint(self.colors.background, 0.5))
                .into_any_element()
        } else {
            let frame = crate::window_frame::Frame::of(window, cx);
            let bar = frame.as_ref().map(|frame| {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .text_color(paint(self.colors.foreground, 1.0))
                    .child(frame.title_bar(self.host.clone()))
            });
            let layer = frame.map(|frame| {
                let this = cx.entity();
                let close = move |_: &mut Window, cx: &mut gpui::App| this.update(cx, |this, cx| this.leave(cx));
                frame.over(&self.kit, DIALOG_SCREEN, &self.colors, false, close, window, cx)
            });
            view.relative()
                .bg(paint(t::frame(&self.colors), 1.0))
                .children(bar)
                .children(layer)
                .child(self.kit.record().flush())
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_commands_follow_the_release_archive() {
        let url = "https://github.com/servorra/boltty/releases/download/v2.2.1/";
        let release = install_commands_for("vps", "2.2.1", "2.2.1");
        assert_eq!(
            release,
            format!(
                "# on vps, in bash, as your own user (needs curl and zstd)\n\
                 curl -fLO {url}boltty-server-2.2.1-x86_64-linux-static.tar.zst\n\
                 curl -fLO {url}SHA256SUMS\n\
                 sha256sum -c --ignore-missing SHA256SUMS\n\
                 tar --zstd -xf boltty-server-2.2.1-x86_64-linux-static.tar.zst\n\
                 mkdir -p ~/.local/bin\n\
                 install boltty-server-2.2.1-x86_64-linux-static/boltty-{{server,cli}} ~/.local/bin/"
            )
        );
        let dev = install_commands_for("vps\nrm -rf ~", "2.2.2-dev.1", "2.2.1");
        let (head, rest) = dev.split_once('\n').unwrap();
        assert_eq!(head, "# on vpsrm -rf ~, in bash, as your own user (needs curl and zstd)");
        let (note, rest) = rest.split_once('\n').unwrap();
        assert_eq!(
            note,
            "# Boltty 2.2.2-dev.1 is a development build: these are the programs of 2.2.1, the release it builds on"
        );
        assert_eq!(rest, release.split_once('\n').unwrap().1);
    }
}
