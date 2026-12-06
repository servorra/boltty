//! A git worktree per tab (mockups/worktree-tab.html and its Rules; Marc's Y123 to Y126 A).
//!
//! The arrow beside each "New tab" opens a menu: a plain tab, a new worktree tab, an agent in a new worktree, and the
//! repository's worktrees. The New worktree dialog is filled from the focused pane: a branch (new, existing, or one a
//! worktree already has, which it offers to open), the branch it starts from, the folder (from the `worktree_folder`
//! template), what starts in it (the shell or an agent with a task) and where it opens. The command is shown before it
//! runs, and runs in the new tab's own shell after Create, quoted for that shell, so git's hooks, filters and errors
//! are in the pane like any command; the tab moves into the folder, and the agent starts, only if git succeeded.
//! Nothing is created while the dialog is open.
//!
//! The list reads the repository's own records each time it opens (boltty-git's `worktrees`, which runs no program).
//! Removing is held for the main folder, a locked worktree, uncommitted changes and a folder a tab or another program
//! is in; the question names the ignored files the removal loses, with their sizes, and `git worktree remove` then
//! runs in a new tab of the main folder. Boltty never deletes a branch, never forces a removal, and closing a tab never
//! touches its folder.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use boltty_core::shell_quote::{Rules, quote, rules_of};
use boltty_git::worktrees::{self, Held, Repository, Worktree};
use boltty_state::keys::Key;
use gpui::{
    AnyElement, App, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, Styled, Window, div, point, px,
};
use serde_json::{Map, Value, json};

use super::{MainWindow, SCREEN, chord_of};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    icons::Icon,
    popover::{Opener, Placement},
    tokens as t,
};

pub(super) const MENU_SCREEN: &str = "plus-menu";
pub(super) const DIALOG_SCREEN: &str = "worktree-dialog";
pub(super) const LIST_SCREEN: &str = "worktree-list";
pub(super) const REMOVE_SCREEN: &str = "worktree-remove";
/// The arrows beside the title bar's and the side tabs' "New tab" (main-window controls).
pub(super) const ARROW_ID: u32 = 31_000;
pub(super) const SIDE_ARROW_ID: u32 = 31_001;
pub(super) const ARROW_LABEL: &str = "More ways to open a tab";
/// The default of `worktree_folder`.
pub const DEFAULT_TEMPLATE: &str = "{repository}.worktrees/{branch}";

const MENU_NOTE: &str = "A worktree is a second folder of the same repository on its own branch.";
const OUTSIDE_NOTE: &str = "This folder is not in a git repository.";
const NO_GIT_NOTE: &str = "Worktrees need git, which is not on the PATH.";
const NEW_BRANCH: &str = "A new branch.";
const EXISTING_BRANCH: &str = "An existing branch: it will be checked out.";
const FOLDER_EXISTS: &str = "This folder exists. Choose another name.";
const LOST_TEXT: &str =
    "The folder is deleted. Git has no copy of these ignored items, so they are lost:";
const FIELDS: [&str; 4] = ["Branch", "From", "Folder", "Task"];
const BRANCH: usize = 0;
const FROM: usize = 1;
const FOLDER: usize = 2;
const TASK: usize = 3;
const MENU_ITEMS: Group = Group::vertical("plus-menu-items");
const START: Group = Group::horizontal("worktree-start");
const OPEN: Group = Group::horizontal("worktree-open");
const DIALOG_BUTTONS: Group = Group::horizontal("worktree-buttons");
const REMOVE_BUTTONS: Group = Group::horizontal("worktree-remove-buttons");

/// What the window keeps for worktrees.
#[derive(Default)]
pub(super) struct WorktreeTabs {
    /// The pane the menu or the dialog was opened from.
    pane: Option<String>,
    dialog: Option<Dialog>,
    list: Option<List>,
    question: Option<Question>,
    /// The folder the next terminal `spawn_terminal` opens starts in.
    pub(super) spawn_cwd: Option<String>,
    /// The planted fault `list-remembered`: the list as it was first read.
    remembered: HashMap<PathBuf, Vec<Worktree>>,
    /// "New git worktree" in the agent picker.
    pub(super) picker_switch: bool,
}

/// The open New worktree dialog.
struct Dialog {
    main_folder: PathBuf,
    fields: [String; 4],
    folder_edited: bool,
    /// The field typing goes to: the one whose control has the keyboard (Branch when the dialog opens).
    field: usize,
    /// Each field's own keyboard focus, so Tab, a click and typing agree on one field.
    focus: [FocusHandle; 4],
    all: bool,
    /// 0: the shell; n: agent tool n - 1.
    start: usize,
    split: bool,
    /// The planted fault `folder-checked-once`: the folder field's text and whether that folder was taken, as looked
    /// at when the field last changed.
    folder_seen: Option<(String, bool)>,
}

/// The open list.
struct List {
    main_folder: PathBuf,
    rows: Vec<ListRow>,
}

struct ListRow {
    tree: Worktree,
    facts: String,
    changes: String,
    held: Option<String>,
    ahead: Option<usize>,
}

/// The open Remove question.
struct Question {
    main_folder: PathBuf,
    branch: String,
    folder: PathBuf,
    ahead: Option<usize>,
    lost: Vec<String>,
    keep: FocusHandle,
}

/// What the dialog's fields say now.
struct Check {
    help: String,
    folder_help: String,
    task_help: String,
    /// The command as typed into the new tab's shell.
    line: String,
    /// What the dialog shows (the same text, escaped for drawing and the record).
    shown: String,
    /// A worktree that already has the branch.
    taken: Option<PathBuf>,
    can_create: bool,
}

/// The record group of list row `index`'s buttons, made once per index.
fn row_group(index: usize) -> Group {
    static NAMES: OnceLock<Mutex<Vec<&'static str>>> = OnceLock::new();
    let mut names = NAMES.get_or_init(Mutex::default).lock().unwrap();
    while names.len() <= index {
        let name = format!("worktree-row:{}", names.len());
        names.push(Box::leak(name.into_boxed_str()));
    }
    Group::horizontal(names[index])
}

/// Text from a repository or the user, as drawn and recorded: control and bidi characters as U+FFFD (the planted fault
/// `bidi-raw` keeps them).
pub(super) fn shown(text: &str, raw: bool) -> String {
    if raw {
        text.to_owned()
    } else {
        super::side_tabs::escape(text)
    }
}

impl MainWindow {
    fn home(&self) -> Option<String> {
        boltty_core::platform::home_dir().and_then(|home| home.to_str().map(str::to_owned))
    }

    fn tilde(&self, path: &Path) -> String {
        boltty_state::blocks::home_short(&path.to_string_lossy(), self.home().as_deref())
    }

    fn pane_cwd(&self, pane: &str) -> Option<String> {
        self.client
            .exchange(3, "terminal_cwd", &json!({"tab_id": pane}))
            .ok()
            .and_then(|reply| reply["cwd"].as_str().map(str::to_owned))
    }

    /// The shell a new tab starts, as the server names it.
    fn new_tab_shell(&self) -> String {
        self.client
            .exchange(3, "shell_defaults", &json!({}))
            .ok()
            .and_then(|reply| reply["argv"][0].as_str().map(str::to_owned))
            .unwrap_or_default()
    }

    /// Whether git is on the window's PATH.
    fn git_found() -> bool {
        boltty_client::agent_launch::installed("git", std::env::var_os("PATH").as_deref())
    }

    /// The repository of the focused pane, with why the worktree entries are disabled when there is none.
    fn menu_repository(&self) -> Result<Repository, &'static str> {
        // A host's folders are not on this computer's disk.
        if !self.reads_local_disk() {
            return Err(super::remote_link::NOT_REMOTE);
        }
        if !Self::git_found() {
            return Err(NO_GIT_NOTE);
        }
        let cwd = self
            .worktrees
            .pane
            .as_deref()
            .and_then(|pane| self.pane_cwd(pane));
        cwd.and_then(|cwd| Repository::of(Path::new(&cwd)))
            .ok_or(OUTSIDE_NOTE)
    }

    /// A click on "New tab": a plain tab (the planted fault `plus-opens-dialog` opens the New worktree dialog).
    pub(super) fn new_tab_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.kit.record().faults().plus_opens_dialog() {
            self.worktree_entry(0, None, window, cx);
            return;
        }
        self.act(window, cx, Self::new_tab);
    }

    /// The arrow beside a "New tab": it opens the menu.
    pub(super) fn plus_arrow(
        &self,
        id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.entity();
        let arrow = Control::new(Kind::IconButton, id, ARROW_LABEL)
            .icon(Icon::ChevronDown)
            .on_click(move |window, cx| {
                this.update(cx, |this, cx| this.open_plus_menu(id, window, cx))
            });
        self.kit.build(SCREEN, arrow, window, cx)
    }

    fn open_plus_menu(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.worktrees.pane = self.focused_pane(window, cx);
        let Some(opener) = Opener::control(&self.kit, SCREEN, id) else {
            return;
        };
        self.popover
            .open(MENU_SCREEN, opener, Placement::Beside, window, cx);
        self.popover.resize_list(4);
        cx.notify();
    }

    /// The menu: a plain tab, the two worktree entries (disabled with the reason outside a repository or without
    /// git), the list, and the note.
    pub(super) fn plus_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let colors = self.colors.clone();
        let repository = self.menu_repository();
        let faults = self.kit.record().faults();
        let enabled = repository.is_ok();
        let name = repository
            .as_ref()
            .ok()
            .and_then(|repo| {
                repo.main_folder()
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .map(|name| shown(&name, false));
        let note = match &repository {
            Ok(_) => MENU_NOTE,
            Err(why) => why,
        };
        let entries: [(String, bool, u8); 4] = [
            ("New tab".to_owned(), true, 0),
            ("New worktree tab\u{2026}".to_owned(), enabled, 1),
            (
                "Start an agent in a new worktree\u{2026}".to_owned(),
                enabled && !self.post_ai,
                2,
            ),
            (
                name.map_or_else(
                    || "Worktrees\u{2026}".to_owned(),
                    |name| format!("Worktrees of {name}\u{2026}"),
                ),
                enabled,
                3,
            ),
        ];
        let mut column = div()
            .relative()
            .flex()
            .flex_col()
            .w(px(t::MENU_WIDTH * 1.3))
            .p(px(t::POPOVER_PADDING))
            .gap(px(t::SPACE_4))
            .text_size(px(t::TEXT_UI));
        for (index, (label, on, which)) in entries.into_iter().enumerate() {
            let this = cx.entity();
            let item = Control::new(Kind::MenuItem, 10 + index as u32, label)
                .group(MENU_ITEMS)
                .enabled(on)
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| this.plus_menu_pick(which, window, cx));
                });
            let built = self.kit.build(MENU_SCREEN, item, window, cx);
            // The planted fault `disabled-still-opens`: a disabled entry still drawn and recorded disabled, whose row
            // acts on the button's release anyway, past the controls' own check.
            if !on && faults.disabled_still_opens() {
                let this = cx.entity();
                column = column.child(
                    div()
                        .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                            this.update(cx, |this, cx| this.plus_menu_pick(which, window, cx));
                        })
                        .child(built),
                );
            } else {
                column = column.child(built);
            }
        }
        let record = self.kit.record().clone();
        let mut fields = Map::new();
        fields.insert("text".into(), json!(note));
        record.set_landmark_fields("plus-menu-note", 0, fields);
        column = column.child(
            div()
                .relative()
                .text_color(paint(colors.muted_foreground, 1.0))
                .child(note.to_owned())
                .child(record.landmark("plus-menu-note", 0)),
        );
        self.popover_card(column.into_any_element(), window, cx)
    }

    /// The popover around `content`, its keys the window's own (the open screen decides), over a backdrop that closes
    /// it on a press outside.
    fn popover_card(
        &mut self,
        content: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let colors = self.colors.clone();
        let keys = cx.entity();
        let closer = cx.entity();
        let card = self.popover.element(
            &self.kit,
            &colors,
            content,
            move |event, window, cx: &mut App| {
                keys.update(cx, |this, cx| {
                    if this.worktree_key(event, window, cx) {
                        cx.stop_propagation();
                        cx.notify();
                    }
                });
            },
            move |window, cx| closer.update(cx, |this, cx| this.close_popover(window, cx)),
            window,
        )?;
        let backdrop = cx.entity();
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    backdrop.update(cx, |this, cx| this.close_popover(window, cx));
                })
                .child(card)
                .into_any_element(),
        )
    }

    fn plus_menu_pick(&mut self, which: u8, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popover(window, cx);
        match which {
            0 => self.act(window, cx, Self::new_tab),
            1 => self.open_worktree_dialog(None, window, cx),
            2 => self.open_worktree_dialog(Some(0), window, cx),
            _ => self.open_worktree_list(window, cx),
        }
    }

    /// The palette's and the picker's way in: the dialog (with agent tool `agent` chosen), or the list.
    pub(super) fn worktree_entry(
        &mut self,
        which: u8,
        agent: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.worktrees.pane = self.focused_pane(window, cx);
        if self.menu_repository().is_err() && !self.kit.record().faults().disabled_still_opens() {
            self.notice = Some(
                self.menu_repository()
                    .err()
                    .unwrap_or(OUTSIDE_NOTE)
                    .to_owned(),
            );
            cx.notify();
            return;
        }
        match which {
            0 => self.open_worktree_dialog(agent, window, cx),
            _ => self.open_worktree_list(window, cx),
        }
    }

    // ---------------------------------------------------------------- the dialog

    fn open_worktree_dialog(
        &mut self,
        agent: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cwd = self
            .worktrees
            .pane
            .as_deref()
            .and_then(|pane| self.pane_cwd(pane));
        let repository = self.menu_repository().ok();
        // The planted fault `disabled-still-opens` opens the dialog outside a repository too, on the pane's folder.
        let main_folder = match (&repository, cwd.as_deref()) {
            (Some(repository), _) => repository.main_folder().to_path_buf(),
            (None, Some(cwd)) if self.kit.record().faults().disabled_still_opens() => {
                Path::new(cwd).to_path_buf()
            }
            _ => return,
        };
        let from = cwd
            .as_deref()
            .and_then(|cwd| boltty_state::pane_input::git_branch(Path::new(cwd)))
            .or_else(|| {
                repository
                    .as_ref()
                    .and_then(|repository| repository.main_branch())
            })
            .unwrap_or_default();
        let agents_offered = !self.post_ai || self.kit.record().faults().ai_off_offers_agents();
        let start = agent
            .filter(|_| agents_offered && self.agent_tool_count() > 0)
            .map_or(0, |tool| tool + 1);
        let mut dialog = Dialog {
            main_folder,
            fields: [String::new(), from, String::new(), String::new()],
            folder_edited: false,
            field: BRANCH,
            focus: std::array::from_fn(|_| cx.focus_handle()),
            all: false,
            start,
            split: false,
            folder_seen: None,
        };
        dialog.fields[FOLDER] = self.folder_for(&dialog);
        self.worktrees.dialog = Some(dialog);
        let opener = self
            .worktrees
            .pane
            .clone()
            .map(|pane| Opener::point(point(px(0.0), px(0.0)), pane));
        if let Some(opener) = opener {
            self.popover.open(
                DIALOG_SCREEN,
                opener,
                Placement::Centred {
                    top: t::TITLE_BAR_HEIGHT + t::SPACE_12,
                },
                window,
                cx,
            );
        }
        // Branch has the keyboard when the dialog opens. The planted fault `dialog-opens-unfocused` leaves it with
        // the popover.
        if !self.kit.record().faults().dialog_opens_unfocused()
            && let Some(dialog) = self.worktrees.dialog.as_ref()
        {
            window.focus(&dialog.focus[BRANCH], cx);
        }
        cx.notify();
    }

    /// The folder the template gives for the dialog's branch, as the field shows it (home as ~).
    fn folder_for(&self, dialog: &Dialog) -> String {
        let template = if self.kit.record().faults().template_ignored() {
            DEFAULT_TEMPLATE.to_owned()
        } else {
            self.worktree_template.clone()
        };
        let branch = dialog.fields[BRANCH].replace('/', "-");
        let folder = template
            .replace("{repository}", &dialog.main_folder.to_string_lossy())
            .replace("{branch}", &branch);
        let folder = if Path::new(&folder).is_absolute() {
            PathBuf::from(folder)
        } else {
            dialog
                .main_folder
                .parent()
                .unwrap_or(Path::new("/"))
                .join(folder)
        };
        self.tilde(&folder)
    }

    /// A folder field's text as a path: `~/` is the home folder.
    fn folder_path(&self, text: &str) -> PathBuf {
        match (text.strip_prefix("~/"), self.home()) {
            (Some(rest), Some(home)) => Path::new(&home).join(rest),
            _ if text == "~" => PathBuf::from(self.home().unwrap_or_default()),
            _ => PathBuf::from(text),
        }
    }

    /// What the dialog's fields say: the help lines, the command, and whether Create may run it.
    fn dialog_check(&self, dialog: &Dialog) -> Check {
        let faults = self.kit.record().faults();
        let repository = Repository::of(&dialog.main_folder);
        let branch = &dialog.fields[BRANCH];
        let named = if faults.mockup_name_rule() {
            if branch.is_empty() {
                Err("Name the branch.")
            } else if branch.contains(' ') {
                Err("Git does not accept this branch name.")
            } else {
                Ok(())
            }
        } else {
            worktrees::check_branch_name(branch)
        };
        let mut taken = None;
        let mut existing = false;
        let help = match named {
            Err(why) => why.to_owned(),
            Ok(()) => match repository.as_ref() {
                Some(repo) if repo.has_branch(branch) => {
                    existing = true;
                    match repo.worktree_of_branch(branch) {
                        Some(folder) => {
                            let text = format!("It is already in {}.", self.tilde(&folder));
                            taken = Some(folder);
                            text
                        }
                        None => EXISTING_BRANCH.to_owned(),
                    }
                }
                _ => NEW_BRANCH.to_owned(),
            },
        };
        let folder = self.folder_path(&dialog.fields[FOLDER]);
        let occupied = match &dialog.folder_seen {
            Some((text, taken))
                if faults.folder_checked_once() && *text == dialog.fields[FOLDER] =>
            {
                *taken
            }
            _ => self.folder_taken(&folder),
        };
        let folder_help = if occupied {
            FOLDER_EXISTS.to_owned()
        } else {
            String::new()
        };
        let shell = self.new_tab_shell();
        let rules = if faults.posix_quoting_in_fish() {
            Rules::Posix
        } else {
            rules_of(&shell).unwrap_or(Rules::Posix)
        };
        let q = |text: &str| quote(rules, text);
        let repo = if faults.unquoted_repo() {
            dialog.main_folder.to_string_lossy().into_owned()
        } else {
            q(&dialog.main_folder.to_string_lossy())
        };
        let name = if faults.unquoted_branch() {
            branch.clone()
        } else {
            q(branch)
        };
        let dir = q(&folder.to_string_lossy());
        let add = if existing {
            format!("git -C {repo} worktree add {dir} {name}")
        } else {
            format!(
                "git -C {repo} worktree add -b {name} {dir} {}",
                q(&dialog.fields[FROM])
            )
        };
        let join = if faults.agent_starts_anyway() {
            "; "
        } else {
            " && "
        };
        let mut line = format!("{add}{join}cd {dir}");
        let mut task_help = String::new();
        if dialog.start > 0
            && let Some(tool) = self.agent_tool_command(dialog.start - 1)
        {
            let task = &dialog.fields[TASK];
            if task.is_empty() {
                line.push_str(&format!("{join}{tool}"));
            } else {
                let task_faults = boltty_client::agent_launch::TaskFaults {
                    posix_only: faults.posix_quoting_in_fish(),
                    unknown_as_posix: true,
                    dash_typed: faults.dash_task_accepted(),
                    controls_typed: faults.task_controls_kept(),
                };
                match boltty_client::agent_launch::task_line(&tool, task, &shell, task_faults) {
                    Ok(agent) => line.push_str(&format!("{join}{agent}")),
                    Err(why) => task_help = why,
                }
            }
        }
        let can_create = named.is_ok() && taken.is_none() && !occupied && task_help.is_empty();
        let shown_text = shown(&line, faults.bidi_raw());
        Check {
            help: shown(&help, faults.bidi_raw()),
            folder_help,
            task_help,
            line,
            shown: shown_text,
            taken,
            can_create,
        }
    }

    /// The command of configured agent tool `index`.
    fn agent_tool_command(&self, index: usize) -> Option<String> {
        self.agent_tools_list()
            .get(index)
            .map(|tool| tool.command.clone())
    }

    /// A key while a worktree screen is open: every key is the screen's.
    fn worktree_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.popover.screen() {
            Some(DIALOG_SCREEN) => {
                self.dialog_key(event, window, cx);
                true
            }
            Some(REMOVE_SCREEN) => {
                let chord = chord_of(&event.keystroke);
                if chord.is_some_and(|chord| matches!(chord.key, Key::Enter | Key::Escape)) {
                    let enter = chord.is_some_and(|chord| chord.key == Key::Enter);
                    if enter && self.kit.record().faults().enter_removes() {
                        self.remove_now(window, cx);
                    } else {
                        self.close_question(window, cx);
                    }
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn dialog_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chord) = chord_of(&event.keystroke) else {
            let typed = event.keystroke.key_char.clone().unwrap_or_default();
            self.dialog_type(&typed);
            return;
        };
        let (ctrl, shift, alt) = (chord.mods.ctrl, chord.mods.shift, chord.mods.alt);
        let task_offered = !self.post_ai || self.kit.record().faults().ai_off_offers_agents();
        let keeps_typing = self.kit.record().faults().tab_keeps_typing();
        let Some(dialog) = self.worktrees.dialog.as_mut() else {
            return;
        };
        // Typing goes to the field that has the keyboard, however it got there (Tab, a click, opening). The planted
        // fault `tab-keeps-typing` keeps the field it was in.
        if !keeps_typing
            && let Some(index) = dialog.focus.iter().position(|focus| focus.is_focused(window))
        {
            dialog.field = index;
        }
        match chord.key {
            Key::Escape => self.close_popover(window, cx),
            Key::Enter if !shift && !alt => self.create_worktree(window, cx),
            Key::Tab => {
                let count = if task_offered { 4 } else { 3 };
                dialog.field = if shift {
                    (dialog.field + count - 1) % count
                } else {
                    (dialog.field + 1) % count
                };
                dialog.all = false;
                window.focus(&dialog.focus[dialog.field], cx);
            }
            Key::Char('a') if ctrl && !alt => dialog.all = true,
            Key::Char('v') if ctrl && !alt => {
                let text = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .unwrap_or_default();
                self.dialog_type(&text);
            }
            Key::Backspace if !ctrl && !alt => {
                let field = dialog.field;
                if std::mem::take(&mut dialog.all) {
                    dialog.fields[field].clear();
                } else {
                    dialog.fields[field].pop();
                }
                self.dialog_edited(field);
            }
            _ if !ctrl && !alt => {
                let typed = event.keystroke.key_char.clone().unwrap_or_default();
                self.dialog_type(&typed);
            }
            _ => {}
        }
    }

    /// Text typed or pasted into the dialog's field with the keyboard. The task loses its control characters as it
    /// comes in; the branch and the folder keep everything, so a name git refuses is refused, never changed.
    fn dialog_type(&mut self, typed: &str) {
        let kept = self.kit.record().faults().task_controls_kept();
        let Some(dialog) = self.worktrees.dialog.as_mut() else {
            return;
        };
        let field = dialog.field;
        let text: String = if field == TASK && !kept {
            typed.chars().filter(|c| !c.is_control()).collect()
        } else {
            typed.to_owned()
        };
        if text.is_empty() {
            return;
        }
        if std::mem::take(&mut dialog.all) {
            dialog.fields[field].clear();
        }
        dialog.fields[field].push_str(&text);
        self.dialog_edited(field);
    }

    /// Whether a worktree may not go into `folder`: it exists, as anything (with the planted fault
    /// `reuses-empty-folder`, only as a folder that holds something).
    fn folder_taken(&self, folder: &Path) -> bool {
        match std::fs::symlink_metadata(folder) {
            Err(_) => false,
            Ok(meta) if self.kit.record().faults().reuses_empty_folder() && meta.is_dir() => {
                std::fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_some())
            }
            Ok(_) => true,
        }
    }

    /// After field `field` changed: the folder follows the branch until the folder is edited.
    fn dialog_edited(&mut self, field: usize) {
        let Some(dialog) = self.worktrees.dialog.as_mut() else {
            return;
        };
        if field == FOLDER {
            dialog.folder_edited = true;
        }
        if field == BRANCH && !dialog.folder_edited {
            let folder = {
                let dialog = self.worktrees.dialog.as_ref().unwrap();
                self.folder_for(dialog)
            };
            if let Some(dialog) = self.worktrees.dialog.as_mut() {
                dialog.fields[FOLDER] = folder;
            }
        }
        if field == BRANCH && self.kit.record().faults().dialog_runs_add() {
            // The planted fault: the dialog tries the branch out with git while it is open.
            if let Some(dialog) = &self.worktrees.dialog {
                let probe =
                    std::env::temp_dir().join(format!("boltty-probe-{}", std::process::id()));
                let _ = std::process::Command::new("git")
                    .arg("-C")
                    .arg(&dialog.main_folder)
                    .args(["worktree", "add", "--detach"])
                    .arg(&probe)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
        }
        if self.kit.record().faults().folder_checked_once()
            && let Some(dialog) = &self.worktrees.dialog
        {
            // The planted fault: the folder is looked at once, as the field changes, and never again.
            let text = dialog.fields[FOLDER].clone();
            let taken = self.folder_taken(&self.folder_path(&text));
            if let Some(dialog) = self.worktrees.dialog.as_mut() {
                dialog.folder_seen = Some((text, taken));
            }
        }
    }

    /// Create: the folder is looked at again (one made since the dialog opened is never used), then a new tab (or a
    /// split) opens in the repository's main folder and the command is typed into its shell.
    fn create_worktree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &self.worktrees.dialog else {
            return;
        };
        let check = self.dialog_check(dialog);
        if !check.can_create {
            return;
        }
        let folder = self.folder_path(&dialog.fields[FOLDER]);
        if !self.kit.record().faults().folder_checked_once()
            && std::fs::symlink_metadata(&folder).is_ok()
        {
            cx.notify();
            return;
        }
        let split = dialog.split && !self.kit.record().faults().split_ignored();
        let main = dialog.main_folder.clone();
        let line = if self.kit.record().faults().shown_differs_from_run() {
            check
                .line
                .replacen(" worktree add -b ", " worktree add -B ", 1)
        } else {
            check.line.clone()
        };
        self.worktrees.dialog = None;
        self.close_popover(window, cx);
        if self.kit.record().faults().boltty_runs_worktree_add() {
            // The planted fault: Boltty runs git itself, out of sight, and only the cd is typed.
            let _ = std::process::Command::new("sh")
                .args([
                    "-c",
                    line.split(" && cd ").next().unwrap_or_default(),
                ])
                .current_dir(&main)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        self.open_in_folder(&main, split, Some(line), window, cx);
    }

    /// A new tab (or a split of the focused tab) whose shell starts in `folder`; `line`, when given, is typed into it
    /// once its prompt is there.
    fn open_in_folder(
        &mut self,
        folder: &Path,
        split: bool,
        line: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.worktrees.spawn_cwd = Some(folder.to_string_lossy().into_owned());
        let before: Vec<String> = self.panes.keys().cloned().collect();
        let opened = if split {
            self.split(boltty_core::layout::Axis::Columns, window, cx)
        } else {
            self.new_tab(window, cx)
        };
        self.worktrees.spawn_cwd = None;
        if let Err(message) = opened {
            self.notice = Some(message);
            cx.notify();
            return;
        }
        // Read back, and the keyboard to the new pane (closing the dialog gave it back to the pane it came from).
        self.after_change(window, cx);
        let new = self.panes.keys().find(|id| !before.contains(id)).cloned();
        // The shell's own start-up files may change its folder (a `cd` in .bashrc), so the line starts with one.
        let rules = rules_of(&self.new_tab_shell()).unwrap_or(Rules::Posix);
        let cd = format!("cd {}", quote(rules, &folder.to_string_lossy()));
        let line = Some(match line {
            Some(line) => format!("{cd} && {line}"),
            None => cd,
        });
        if let (Some(id), Some(line)) = (new, line) {
            let client = self.client.clone();
            cx.background_executor()
                .spawn(async move {
                    let _ = boltty_client::agent_launch::type_line(&client, &id, &line, false);
                })
                .detach();
        }
        cx.notify();
    }

    /// The dialog.
    pub(super) fn worktree_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let colors = self.colors.clone();
        let faults = self.kit.record().faults();
        let dialog = self.worktrees.dialog.as_ref()?;
        let check = self.dialog_check(dialog);
        let agents_offered = !self.post_ai || faults.ai_off_offers_agents();
        let record = self.kit.record().clone();
        let mut column = div()
            .relative()
            .flex()
            .flex_col()
            .w(px(t::MENU_WIDTH * 2.4))
            .p(px(t::SPACE_12))
            .gap(px(t::SPACE_8))
            .text_size(px(t::TEXT_UI));
        let line_landmark = |name: &'static str, text: String| {
            let mut fields = Map::new();
            fields.insert("text".into(), json!(text));
            record.set_landmark_fields(name, 0, fields);
            div()
                .relative()
                .min_h(px(t::SPACE_12))
                .text_color(paint(colors.muted_foreground, 1.0))
                .child(text)
                .child(record.landmark(name, 0))
        };
        let fields = dialog.fields.clone();
        let focused_field = dialog.field;
        // The field draws its own focus outline; the planted fault `dialog-wrapper-outline` adds the old second one.
        let wrapper_outline = faults.dialog_wrapper_outline();
        for (index, label) in FIELDS.iter().enumerate() {
            if index == TASK && !agents_offered {
                continue;
            }
            let text = fields[index].clone();
            let drawn = if index == BRANCH {
                shown(&text, faults.bidi_raw())
            } else {
                shown(&text, false)
            };
            let content = div()
                .flex()
                .items_center()
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_color(paint(colors.foreground, 1.0))
                .child(drawn);
            let field = Control::new(Kind::Field, 20 + index as u32, *label)
                .field_text(text)
                .focus(dialog.focus[index].clone())
                .content(content);
            let picker = cx.entity();
            let mut row = div()
                .flex()
                .flex_col()
                .gap(px(t::SPACE_4))
                .child(
                    div()
                        .text_color(paint(colors.muted_foreground, 1.0))
                        .child(*label),
                )
                .child(
                    div()
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            picker.update(cx, |this, cx| {
                                if let Some(dialog) = this.worktrees.dialog.as_mut() {
                                    dialog.field = index;
                                    dialog.all = false;
                                }
                                cx.notify();
                            });
                        })
                        .when_field(index == focused_field && wrapper_outline, colors.ring)
                        .child(self.kit.build(DIALOG_SCREEN, field, window, cx)),
                );
            match index {
                BRANCH => row = row.child(line_landmark("worktree-help", check.help.clone())),
                FOLDER => {
                    row = row.child(line_landmark(
                        "worktree-folder-help",
                        check.folder_help.clone(),
                    ))
                }
                TASK => {
                    row = row.child(line_landmark("worktree-task-help", check.task_help.clone()))
                }
                _ => {}
            }
            column = column.child(row);
        }
        // What starts in it: the shell, or an agent (none with AI features off).
        let mut starts = div().flex().gap(px(t::SPACE_4));
        let mut names = vec!["Shell".to_owned()];
        if agents_offered {
            names.extend(self.agent_tools_list().iter().map(|tool| tool.name.clone()));
        }
        for (index, name) in names.into_iter().enumerate() {
            let this = cx.entity();
            let segment = Control::new(Kind::Segment, 40 + index as u32, shown(&name, false))
                .group(START)
                .checked(dialog.start == index)
                .on_click(move |_, cx| {
                    this.update(cx, |this, cx| {
                        if let Some(dialog) = this.worktrees.dialog.as_mut() {
                            dialog.start = index;
                        }
                        cx.notify();
                    })
                });
            starts = starts.child(self.kit.build(DIALOG_SCREEN, segment, window, cx));
        }
        column = column.child(starts);
        let mut opens = div().flex().gap(px(t::SPACE_4));
        for (index, name) in ["New tab", "Split right"].into_iter().enumerate() {
            let this = cx.entity();
            let segment = Control::new(Kind::Segment, 50 + index as u32, name)
                .group(OPEN)
                .checked(dialog.split == (index == 1))
                .on_click(move |_, cx| {
                    this.update(cx, |this, cx| {
                        if let Some(dialog) = this.worktrees.dialog.as_mut() {
                            dialog.split = index == 1;
                        }
                        cx.notify();
                    })
                });
            opens = opens.child(self.kit.build(DIALOG_SCREEN, segment, window, cx));
        }
        column = column.child(opens);
        column = column.child(line_landmark("worktree-command", check.shown.clone()));
        let mut buttons = div().flex().justify_end().gap(px(t::SPACE_8));
        if let Some(folder) = check.taken.clone() {
            let this = cx.entity();
            let open = Control::new(Kind::Button, 60, "Open that worktree")
                .group(DIALOG_BUTTONS)
                .on_click(move |window, cx| {
                    let folder = folder.clone();
                    this.update(cx, |this, cx| {
                        this.worktrees.dialog = None;
                        this.close_popover(window, cx);
                        this.open_in_folder(&folder, false, None, window, cx);
                    })
                });
            buttons = buttons.child(self.kit.build(DIALOG_SCREEN, open, window, cx));
        }
        let closer = cx.entity();
        let cancel = Control::new(Kind::Button, 61, "Cancel")
            .group(DIALOG_BUTTONS)
            .on_click(move |window, cx| {
                closer.update(cx, |this, cx| this.close_popover(window, cx))
            });
        let creator = cx.entity();
        let create = Control::new(Kind::Button, 62, "Create")
            .group(DIALOG_BUTTONS)
            .primary()
            .enabled(check.can_create)
            .on_click(move |window, cx| {
                creator.update(cx, |this, cx| this.create_worktree(window, cx))
            });
        buttons = buttons
            .child(self.kit.build(DIALOG_SCREEN, cancel, window, cx))
            .child(self.kit.build(DIALOG_SCREEN, create, window, cx));
        column = column.child(buttons);
        column = column.child(record.landmark("worktree-dialog", 0));
        self.popover_card(column.into_any_element(), window, cx)
    }

    // ---------------------------------------------------------------- the list

    fn open_worktree_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(repository) = self.menu_repository() else {
            return;
        };
        let main_folder = repository.main_folder().to_path_buf();
        let faults = self.kit.record().faults();
        let trees = if faults.list_remembered() {
            self.worktrees
                .remembered
                .entry(main_folder.clone())
                .or_insert_with(|| repository.worktrees())
                .clone()
        } else {
            repository.worktrees()
        };
        let main_branch = repository.main_branch();
        let pane_folders = self.all_pane_folders();
        let rows = trees
            .into_iter()
            .map(|tree| {
                let ahead = tree
                    .branch
                    .as_deref()
                    .and_then(|branch| repository.commits_not_in_main(branch));
                if faults.list_runs_git_status() {
                    let _ = std::process::Command::new("git")
                        .args(["status", "--porcelain"])
                        .current_dir(&tree.folder)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status();
                }
                let changed = worktrees::has_changes(&tree.folder).unwrap_or(true);
                let facts = if tree.main {
                    "The main folder".to_owned()
                } else {
                    let mut facts = match (ahead, main_branch.as_deref()) {
                        (Some(0), Some(main)) => format!("All commits are in {main}"),
                        (Some(1), Some(main)) => format!("1 commit not in {main}"),
                        (Some(n), Some(main)) => format!("{n} commits not in {main}"),
                        _ => String::new(),
                    };
                    if tree.locked.is_some() {
                        facts.push_str(if facts.is_empty() {
                            "Locked"
                        } else {
                            " \u{b7} locked"
                        });
                    }
                    facts
                };
                let held = self.held_reason(&repository, &tree, &pane_folders);
                ListRow {
                    changes: if changed {
                        "Uncommitted changes".into()
                    } else {
                        String::new()
                    },
                    tree,
                    facts,
                    held,
                    ahead,
                }
            })
            .collect();
        self.worktrees.list = Some(List { main_folder, rows });
        let opener = self
            .worktrees
            .pane
            .clone()
            .map(|pane| Opener::point(point(px(0.0), px(0.0)), pane));
        if let Some(opener) = opener {
            self.popover.open(
                LIST_SCREEN,
                opener,
                Placement::Centred {
                    top: t::TITLE_BAR_HEIGHT + t::SPACE_12,
                },
                window,
                cx,
            );
        }
        cx.notify();
    }

    /// The folders every terminal of the session server is in.
    fn all_pane_folders(&self) -> Vec<PathBuf> {
        let tabs = self.client.exchange(1, "list_tabs", &json!({})).ok();
        tabs.and_then(|reply| reply["tabs"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|tab| {
                tab["tab_id"]
                    .as_str()
                    .or_else(|| tab["id"].as_str())
                    .map(str::to_owned)
            })
            .filter_map(|id| self.pane_cwd(&id))
            .filter_map(|cwd| std::fs::canonicalize(cwd).ok())
            .collect()
    }

    /// Why Remove is held for `tree`, or None.
    fn held_reason(
        &self,
        repository: &Repository,
        tree: &Worktree,
        panes: &[PathBuf],
    ) -> Option<String> {
        match worktrees::held(repository, tree) {
            Ok(Some(Held::Main)) => return Some("The repository's main folder".into()),
            Ok(Some(Held::Locked(reason))) => {
                return Some(if reason.is_empty() {
                    "It is locked".into()
                } else {
                    format!("It is locked: {}", shown(&reason, false))
                });
            }
            Ok(Some(Held::Changes)) | Err(_) => return Some("It has uncommitted changes".into()),
            Ok(None) => {}
        }
        let folder = std::fs::canonicalize(&tree.folder).unwrap_or_else(|_| tree.folder.clone());
        if panes.iter().any(|pane| pane.starts_with(&folder)) {
            return Some("A tab is open in it".into());
        }
        if !self.kit.record().faults().outside_process_ignored()
            && !boltty_core::platform::processes_in(&folder).is_empty()
        {
            return Some("A program is running in it".into());
        }
        None
    }

    pub(super) fn worktree_list(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let colors = self.colors.clone();
        let faults = self.kit.record().faults();
        let list = self.worktrees.list.as_ref()?;
        let record = self.kit.record().clone();
        let mut column = div()
            .relative()
            .flex()
            .flex_col()
            .w(px(t::MENU_WIDTH * 2.6))
            .p(px(t::SPACE_12))
            .gap(px(t::SPACE_8))
            .text_size(px(t::TEXT_UI));
        let rows: Vec<(usize, String, String, String, String, Option<String>)> = list
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let branch = row
                    .tree
                    .branch
                    .clone()
                    .unwrap_or_else(|| "(detached)".into());
                (
                    index,
                    shown(&branch, faults.bidi_raw()),
                    shown(&self.tilde(&row.tree.folder), faults.bidi_raw()),
                    row.changes.clone(),
                    row.facts.clone(),
                    row.held.clone(),
                )
            })
            .collect();
        for (index, branch, folder, changes, facts, held) in rows {
            let group = row_group(index);
            let this = cx.entity();
            let open = Control::new(Kind::ButtonSmall, 100 + 2 * index as u32, "Open tab")
                .group(group)
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| this.open_list_row(index, window, cx))
                });
            let asker = cx.entity();
            let mut remove =
                Control::new(Kind::ButtonSmall, 101 + 2 * index as u32, "Remove\u{2026}")
                    .group(group)
                    .enabled(held.is_none())
                    .on_click(move |window, cx| {
                        asker.update(cx, |this, cx| this.ask_remove(index, window, cx));
                    });
            if let Some(reason) = &held {
                remove = remove.tooltip(reason.clone());
            }
            let remove = self
                .kit
                .build(LIST_SCREEN, remove, window, cx)
                .into_any_element();
            // The planted fault `held-clickable`: a held Remove, drawn held, still asks when it is pressed.
            let remove = if held.is_some() && faults.held_clickable() {
                let asker = cx.entity();
                div()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        asker.update(cx, |this, cx| this.ask_remove(index, window, cx));
                    })
                    .child(remove)
                    .into_any_element()
            } else {
                remove
            };
            let mut fields = Map::new();
            fields.insert("branch".into(), json!(branch));
            fields.insert("folder".into(), json!(folder));
            fields.insert("changes".into(), json!(changes));
            fields.insert("facts".into(), json!(facts));
            let line = div()
                .relative()
                .flex()
                .items_center()
                .gap(px(t::SPACE_8))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_color(paint(colors.foreground, 1.0))
                                .child(branch.clone()),
                        )
                        .child(
                            div()
                                .text_color(paint(colors.muted_foreground, 1.0))
                                .child(format!("{folder}  {facts}")),
                        ),
                )
                .child(self.kit.build(LIST_SCREEN, open, window, cx))
                .child(remove)
                .child(record.landmark_with_fields("worktree-row", index as u32, fields));
            column = column.child(line);
        }
        column = column.child(record.landmark("worktree-list", 0));
        self.popover_card(column.into_any_element(), window, cx)
    }

    fn open_list_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self
            .worktrees
            .list
            .as_ref()
            .and_then(|list| list.rows.get(index))
            .map(|row| row.tree.folder.clone())
        else {
            return;
        };
        self.close_popover(window, cx);
        self.open_in_folder(&folder, false, None, window, cx);
    }

    // ---------------------------------------------------------------- removing

    fn ignored_lost(&self, folder: &Path) -> Vec<String> {
        worktrees::ignored_items(folder)
            .unwrap_or_default()
            .into_iter()
            .map(|item| {
                let name = String::from_utf8_lossy(&item.name);
                let size = worktrees::size_text(item.bytes);
                let size = if item.complete {
                    size
                } else {
                    format!("at least {size}")
                };
                format!("{} \u{b7} {size}", shown(&name, false))
            })
            .collect()
    }

    fn ask_remove(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.worktrees.list.as_ref() else {
            return;
        };
        let Some(row) = list.rows.get(index) else {
            return;
        };
        let question = Question {
            main_folder: list.main_folder.clone(),
            branch: row.tree.branch.clone().unwrap_or_default(),
            folder: row.tree.folder.clone(),
            ahead: row.ahead,
            lost: self.ignored_lost(&row.tree.folder),
            keep: cx.focus_handle(),
        };
        let keep = question.keep.clone();
        self.worktrees.question = Some(question);
        let opener = self
            .worktrees
            .pane
            .clone()
            .map(|pane| Opener::point(point(px(0.0), px(0.0)), pane));
        if let Some(opener) = opener {
            self.popover.open(
                REMOVE_SCREEN,
                opener,
                Placement::Centred {
                    top: t::TITLE_BAR_HEIGHT + t::SPACE_12,
                },
                window,
                cx,
            );
        }
        window.focus(&keep, cx);
        cx.notify();
    }

    /// Keep it (or Enter, or Escape): the question goes and the list it was asked from is back.
    fn close_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.worktrees.question = None;
        let opener = self
            .worktrees
            .pane
            .clone()
            .map(|pane| Opener::point(point(px(0.0), px(0.0)), pane));
        match (self.worktrees.list.is_some(), opener) {
            (true, Some(opener)) => {
                self.popover.open(
                    LIST_SCREEN,
                    opener,
                    Placement::Centred {
                        top: t::TITLE_BAR_HEIGHT + t::SPACE_12,
                    },
                    window,
                    cx,
                );
                cx.notify();
            }
            _ => self.close_popover(window, cx),
        }
    }

    /// The question and the list both go (after a removal was started).
    fn close_worktree_screens(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.worktrees.question = None;
        self.worktrees.list = None;
        self.close_popover(window, cx);
    }

    /// The command that removes the question's worktree, as typed (quoted for `rules`) or as shown (home as ~).
    fn remove_command(&self, question: &Question, rules: Option<Rules>) -> String {
        let faults = self.kit.record().faults();
        let word = |path: &Path| match rules {
            Some(_) if faults.unquoted_remove() => path.to_string_lossy().into_owned(),
            Some(rules) => quote(rules, &path.to_string_lossy()),
            None => {
                let text = shown(&self.tilde(path), false);
                let plain = text
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "/._-+,:@%=~".contains(c));
                if plain {
                    text
                } else {
                    quote(Rules::Posix, &text)
                }
            }
        };
        let force = if faults.remove_forces() {
            " --force"
        } else {
            ""
        };
        let mut command = format!(
            "git -C {} worktree remove{force} {}",
            word(&question.main_folder),
            word(&question.folder)
        );
        if let Some(rules) = rules.filter(|_| faults.remove_deletes_branch()) {
            command.push_str(&format!(
                " && git -C {} branch -D {}",
                word(&question.main_folder),
                quote(rules, &question.branch)
            ));
        }
        command
    }

    /// Remove folder: the worktree is looked at again first. New uncommitted work keeps the folder (the question
    /// closes and the list says why); a changed list of ignored items is shown instead, with the keyboard on Keep it,
    /// and the next click removes. Then `git worktree remove` is typed into a new tab of the main folder.
    fn remove_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(question) = self.worktrees.question.as_ref() else {
            return;
        };
        let folder = question.folder.clone();
        if worktrees::has_changes(&folder).unwrap_or(true) {
            self.notice = Some(format!(
                "{} has uncommitted changes now, so it was not removed.",
                self.tilde(&folder)
            ));
            self.close_worktree_screens(window, cx);
            return;
        }
        if !self.kit.record().faults().stale_ignored_list() {
            let lost = self.ignored_lost(&folder);
            if lost != question.lost {
                let keep = question.keep.clone();
                if let Some(question) = self.worktrees.question.as_mut() {
                    question.lost = lost;
                }
                window.focus(&keep, cx);
                cx.notify();
                return;
            }
        }
        let shell = self.new_tab_shell();
        let rules = rules_of(&shell).unwrap_or(Rules::Posix);
        let line = self.remove_command(question, Some(rules));
        let main = question.main_folder.clone();
        self.close_worktree_screens(window, cx);
        if self.kit.record().faults().boltty_runs_remove() {
            let _ = std::process::Command::new("sh")
                .args(["-c", &line])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            return;
        }
        self.open_in_folder(&main, false, Some(line), window, cx);
    }

    pub(super) fn worktree_remove(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let colors = self.colors.clone();
        let question = self.worktrees.question.as_ref()?;
        let record = self.kit.record().clone();
        let branch = shown(&question.branch, false);
        let title = format!("Remove the worktree {branch}?");
        let command = self.remove_command(question, None);
        let mut lines = Vec::new();
        if question.lost.is_empty() {
            lines.push("The folder is deleted.".to_owned());
        } else {
            lines.push(LOST_TEXT.to_owned());
        }
        let main_branch = Repository::of(&question.main_folder)
            .and_then(|repo| repo.main_branch())
            .unwrap_or_default();
        lines.push(match question.ahead {
            Some(0) => format!("The branch {branch} stays. All its commits are in {main_branch}."),
            Some(n) => format!("The branch {branch} stays, with {n} commits not in {main_branch}."),
            None => format!("The branch {branch} stays."),
        });
        let mut fields = Map::new();
        fields.insert("title".into(), json!(title));
        fields.insert("command".into(), json!(command));
        fields.insert(
            "lost".into(),
            Value::Array(question.lost.iter().map(|item| json!(item)).collect()),
        );
        fields.insert("text".into(), json!(lines.join("\n")));
        record.set_landmark_fields("worktree-remove", 0, fields);
        let mut column = div()
            .relative()
            .flex()
            .flex_col()
            .w(px(t::MENU_WIDTH * 2.4))
            .p(px(t::SPACE_12))
            .gap(px(t::SPACE_8))
            .text_size(px(t::TEXT_UI))
            .child(div().text_color(paint(colors.foreground, 1.0)).child(title))
            .child(
                div()
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(lines[0].clone()),
            );
        for item in &question.lost {
            column = column.child(div().pl(px(t::SPACE_12)).child(item.clone()));
        }
        column = column
            .child(
                div()
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(lines[1].clone()),
            )
            .child(
                div()
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(command),
            );
        let keeper = cx.entity();
        let keep = Control::new(Kind::Button, 70, "Keep it")
            .group(REMOVE_BUTTONS)
            .primary()
            .focus(question.keep.clone())
            .on_click(move |window, cx| {
                keeper.update(cx, |this, cx| this.close_question(window, cx))
            });
        let remover = cx.entity();
        let remove = Control::new(Kind::Button, 71, "Remove folder")
            .group(REMOVE_BUTTONS)
            .on_click(move |window, cx| remover.update(cx, |this, cx| this.remove_now(window, cx)));
        column = column
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(t::SPACE_8))
                    .child(self.kit.build(REMOVE_SCREEN, remove, window, cx))
                    .child(self.kit.build(REMOVE_SCREEN, keep, window, cx)),
            )
            .child(record.landmark("worktree-remove", 0));
        self.popover_card(column.into_any_element(), window, cx)
    }

    /// The planted fault `close-removes-worktree`: the worktree pane `id` is in is removed as its tab closes.
    pub(super) fn remove_worktree_of_pane(&self, id: &str) {
        let Some(cwd) = self.pane_cwd(id) else {
            return;
        };
        let (Some(top), Some(project)) = (
            boltty_state::project::worktree_of(Path::new(&cwd)),
            boltty_state::project::project_of(Path::new(&cwd)),
        ) else {
            return;
        };
        if top != project {
            let _ = std::process::Command::new("git")
                .arg("-C")
                .arg(&project)
                .args(["worktree", "remove", "--force"])
                .arg(&top)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }

    /// Landmarks of the worktree screens written absent in a frame where their screen is not open.
    pub(super) fn worktree_screens_frame(&mut self) {
        let record = self.kit.record();
        let screen = self.popover.screen();
        if screen != Some(DIALOG_SCREEN) {
            for name in [
                "worktree-dialog",
                "worktree-help",
                "worktree-folder-help",
                "worktree-task-help",
                "worktree-command",
            ] {
                record.landmark_absent(name, 0);
            }
        }
        if screen != Some(LIST_SCREEN) {
            record.landmark_absent("worktree-list", 0);
            for index in 0..self
                .worktrees
                .list
                .as_ref()
                .map_or(0, |list| list.rows.len())
            {
                record.landmark_absent("worktree-row", index as u32);
            }
        }
        if screen != Some(REMOVE_SCREEN) {
            record.landmark_absent("worktree-remove", 0);
        }
        if screen != Some(MENU_SCREEN) {
            record.landmark_absent("plus-menu-note", 0);
        }
    }
}

/// The old outline around a focused field's control, kept for the planted fault `dialog-wrapper-outline`.
trait WhenField {
    fn when_field(self, focused: bool, ring: boltty_state::themes::Color) -> Self;
}

impl WhenField for gpui::Div {
    fn when_field(self, focused: bool, ring: boltty_state::themes::Color) -> Self {
        if focused {
            self.rounded(px(t::RADIUS_ROW))
                .border_1()
                .border_color(paint(ring, 1.0))
        } else {
            self
        }
    }
}
