//! The Settings window: a dialog over the main window with a header holding the section switcher (the eight pages),
//! a body of setting cards that scrolls, and an error banner at its foot while the settings file has a problem.
//!
//! Each page is a module of its own under `settings/pages/` and only says which rows it has ([`Row`]): a title, a
//! description, the config key and the control with its value now. This module lays every page out the same way
//! (the rulebook's Settings row: a card per setting with its title and description on the left and its control on
//! the right, group labels above the groups), builds the controls with the window's control kit, and writes every
//! change through `boltty_state::settings::Settings`, the one store of the settings file, which keeps the file's
//! key order and validates each change. The window that holds Settings applies a change to itself at once
//! (`MainWindow::apply_config`) and looks at the file now and then, so an edit made outside shows too.
//!
//! The control record writes the screen `settings` (`scripts/window-chrome/RECORD.md`, G4 contract): the page, the
//! scroll position, every control with `visible`, the field's text as typed, the slider's value and range, and the
//! landmarks the design gate measures.

pub mod pages;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
};

use boltty_state::{
    field_paste::{LINE, Rule, SECRET, paste},
    config::{Config, DefaultValue, SettingDefault, default_of},
    keys::{Chord, Key},
    line_field::LineField,
    settings::Settings,
    themes::{Appearance, Colors, Theme},
};
use gpui::{
    AnyElement, App, Bounds, FocusHandle, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, ScrollHandle, ScrollWheelEvent, SharedString,
    StatefulInteractiveElement, Styled, Window, canvas, div, point, px,
};
use serde_json::{Value, json};

use crate::control_record::RoundedSurface;
use crate::{
    clipboard_text::{self, is_paste},
    control_look::paint,
    control_record::{ControlRecord, Faults},
    controls::{Control, Group, Kind, Kit, interface_font},
    icons::Icon,
    text_field::{Look, Tell, TextField, Told},
    theme_card::{Face, Mark},
    tokens as t,
    window_theme::ThemeLists,
};

/// The Settings window's name in the control record.
pub const SCREEN: &str = "settings";
/// The section switcher's segments, in the record's group `settings-pages`.
const PAGES_GROUP: Group = Group::vertical("settings-pages");
/// Control ids of the title bar's Close, the footer's Open settings file and the title bar's Reset page to defaults.
const CLOSE_ID: u32 = 2;
const OPEN_FILE_ID: u32 = 3;
pub const RESET_PAGE_ID: u32 = 4;
/// The record's group of Reset page to defaults.
const PAGE_GROUP: Group = Group::horizontal("settings-page");
/// A row's Reset to default takes this place among the row's option ids.
const RESET_PLACE: u32 = 9;
/// A row's fold chevron takes this place among the row's option ids.
const CHEVRON_PLACE: u32 = 8;

/// The record id of the control of row `row` on the page shown (a menu button opens its menu under it).
pub fn row_control_id(row: usize) -> u32 {
    FIRST_ROW_ID + row as u32
}

/// How many rows, group labels and dividers a frame drew.
#[derive(Clone, Copy, Debug, Default)]
struct Drawn {
    rows: u32,
    labels: u32,
    dividers: u32,
}

/// Where the panel sits in the window, in logical px.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PanelPlace {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

/// The panel's place in a window `width` x `height`: its own size where the window has room, else as large as
/// keeps the margin on every side (the section list keeps its width), centred on whole device pixels. Where that would
/// reach into the top `bar` pixels, which hold the window's own buttons, it starts below them instead. The planted
/// `settings-fixed-size` fault keeps its own size whatever the window.
fn panel_place(width: f32, height: f32, bar: f32, scale: f32, fixed: bool) -> PanelPlace {
    let room = |side: f32| side - 2.0 * t::SETTINGS_PANEL_MARGIN;
    let (panel_width, panel_height) = if fixed {
        (t::SETTINGS_PANEL_WIDTH, t::SETTINGS_PANEL_MAX_HEIGHT)
    } else {
        (
            t::SETTINGS_PANEL_WIDTH
                .min(room(width))
                .max(t::SETTINGS_NAV_WIDTH),
            t::SETTINGS_PANEL_MAX_HEIGHT
                .min(room(height))
                .max(t::SETTINGS_HEADER_HEIGHT),
        )
    };
    let whole = |value: f32| (value * scale).round() / scale;
    let centred = whole((height - panel_height) / 2.0);
    let (top, panel_height) = if centred < bar && !fixed {
        let below = height - bar - t::SETTINGS_PANEL_MARGIN;
        (bar, panel_height.min(below).max(t::SETTINGS_HEADER_HEIGHT))
    } else {
        (centred, panel_height)
    };
    PanelPlace {
        left: whole((width - panel_width) / 2.0),
        top,
        width: panel_width,
        height: panel_height,
    }
}
/// Control ids: the page segments, then one per row of the page shown, and each segmented row's options.
const FIRST_PAGE_ID: u32 = 10;
const FIRST_ROW_ID: u32 = 200;
const FIRST_OPTION_ID: u32 = 400;
const OPTIONS_PER_ROW: u32 = 10;
/// A list row's items take ids from here, `ITEMS_PER_LIST` per row of the page.
const FIRST_ITEM_ID: u32 = 4000;
const ITEMS_PER_LIST: u32 = 100;
/// The record's groups of the theme cards (dark, light and Omarchy's) and the colour scheme list.
pub const THEME_DARK_GROUP: &str = "theme-dark";
pub const THEME_LIGHT_GROUP: &str = "theme-light";
pub const THEME_OMARCHY_GROUP: &str = "row:theme-omarchy";
pub const SCHEMES_GROUP: &str = "terminal-schemes";

/// Where a set of theme cards keeps its handles and boxes.
fn card_set(appearance: Appearance) -> usize {
    match appearance {
        Appearance::Dark => 0,
        Appearance::Light => 1,
    }
}

/// The boxes of the dark and the light cards as the last frame drew them.
type CardBoxes = Rc<RefCell<[Vec<Option<Bounds<Pixels>>>; 2]>>;

/// The settings that one change writes: a key and its new value, or None to take the key out of the file.
pub type Changes = Vec<(&'static str, Option<Value>)>;
/// Turns a field's text into the value its key stores, or says what is wrong with it.
pub type Parse = fn(&str) -> Result<Value, String>;
/// What a row writes for the value its control chose, when that is more than its own key set to the value.
pub type Writes = Rc<dyn Fn(&Value) -> Changes>;

/// The pages, in the section list's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Accounts,
    Appearance,
    Terminal,
    Sessions,
    /// Settings > Servers: the session server instances, their profiles and their windows.
    Servers,
    Editor,
    Agents,
    AiHelp,
    History,
    Keys,
}

impl Page {
    pub const ALL: [Page; 11] = [
        Page::General,
        Page::Accounts,
        Page::Appearance,
        Page::Terminal,
        Page::Sessions,
        Page::Servers,
        Page::Editor,
        Page::Agents,
        Page::AiHelp,
        Page::History,
        Page::Keys,
    ];

    /// The pages the section list shows: Post-AI mode leaves out Accounts & models and AI help (the planted
    /// `postai-ai-page` fault keeps AI help, `postai-accounts-page` Accounts & models). The planted
    /// `accounts-page-last` puts Accounts & models at the end.
    pub fn shown(post_ai: bool, faults: Faults) -> Vec<Page> {
        let mut pages: Vec<Page> = Page::ALL
            .into_iter()
            .filter(|page| *page != Page::AiHelp || !post_ai || faults.postai_ai_page())
            .filter(|page| *page != Page::Accounts || !post_ai || faults.is("postai-accounts-page"))
            // The planted fault `servers-page-missing` leaves Settings > Servers out.
            .filter(|page| *page != Page::Servers || !faults.is("servers-page-missing"))
            .collect();
        if faults.is("accounts-page-last")
            && let Some(at) = pages.iter().position(|page| *page == Page::Accounts)
        {
            let page = pages.remove(at);
            pages.push(page);
        }
        pages
    }

    /// The page's name: the switcher's segment and the record's `page`.
    pub fn label(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Accounts => "Accounts & models",
            Page::Appearance => "Appearance",
            Page::Terminal => "Terminal",
            Page::Sessions => "Sessions",
            Page::Servers => "Servers",
            Page::Editor => "Editor",
            Page::Agents => "Agents",
            Page::AiHelp => "AI help",
            Page::History => "History",
            Page::Keys => "Keys",
        }
    }

    /// The page's icon in the section list.
    pub fn icon(self) -> Icon {
        match self {
            Page::General => Icon::Settings,
            Page::Accounts => Icon::Shield,
            Page::Appearance => Icon::Palette,
            Page::Terminal => Icon::Terminal,
            Page::Sessions => Icon::Link,
            Page::Servers => Icon::Terminal,
            Page::Editor => Icon::Edit,
            Page::Agents => Icon::Agent,
            Page::AiHelp => Icon::Message,
            Page::History => Icon::Clock,
            Page::Keys => Icon::Keyboard,
        }
    }

    /// The page's rows for the settings now.
    pub fn rows(self, context: &PageContext<'_>) -> Vec<Row> {
        match self {
            Page::General => pages::general::rows(context),
            Page::Accounts => pages::accounts::rows(context),
            Page::Appearance => pages::appearance::rows(context),
            Page::Terminal => pages::terminal::rows(context),
            Page::Sessions => pages::sessions::rows(context),
            Page::Servers => pages::servers::rows(context),
            Page::Editor => pages::editor::rows(context),
            Page::Agents => pages::agents::rows(context),
            Page::AiHelp => pages::ai_help::rows(context),
            Page::History => pages::history::rows(context),
            Page::Keys => pages::keys::rows(context),
        }
    }
}

/// What a page knows when it lists its rows.
pub struct PageContext<'a> {
    /// The settings as the file holds them now (its defaults where it sets nothing).
    pub config: &'a Config,
    /// Post-AI mode as the session server applies it, which is what the window draws from: a server started with
    /// --post-ai keeps it on whatever the file says.
    pub post_ai: bool,
    /// The server keeps Post-AI on until it restarts, so the switch cannot turn it off.
    pub post_ai_locked: bool,
    /// `pane_commands` as the session server applies it; None before the server said.
    pub pane_commands_applied: Option<&'a str>,
    /// How many of the server's sessions have a title and no handle.
    pub without_handle: u64,
    /// The themes to choose from, dark and light.
    pub themes: &'a ThemeLists,
    /// The window theme's colour tokens now, the file's overrides included.
    pub theme_colors: &'a Colors,
    /// The window's theme now, whose colours the terminal takes where `terminal_colors` sets none.
    pub terminal_theme: &'a Theme,
    /// The theme row the arrows have highlighted and the window previews, by appearance and place in its list.
    pub highlight: Option<(Appearance, usize)>,
    /// The Omarchy card, while Omarchy's colors.toml is there.
    pub omarchy: Option<&'a crate::omarchy_follow::Card>,
    /// The mode Omarchy's theme shows, while the window follows it.
    pub omarchy_mode: Option<Appearance>,
    /// The sheet open in place, if any: a theme file's, or the Add agent editor.
    pub sheet: Option<&'a Sheet>,
    /// The planted faults the pages' rows carry out.
    pub faults: Faults,
    /// What Accounts & models shows beside the settings: open cards, typed keys, test results, the keyring.
    pub accounts: &'a pages::accounts::AccountsPage,
    /// The file's own `language_servers` object, as the user wrote it (not merged with Boltty's servers); None
    /// when the file has no such key. A language row's Reset to default takes its language out of it.
    pub file_servers: Option<&'a Value>,
    /// The colour schemes `boltty-cli import-colors` kept next to the settings file, by name.
    pub imported_schemes: &'a [boltty_state::terminal_schemes::Scheme],
    /// The window's server is the Light instance of this name: its AI and agent pages say so.
    pub light: Option<&'a str>,
    /// What Settings > Servers shows of the servers besides the settings file.
    pub servers: &'a pages::servers::ServersView,
}

/// What a sheet opened in place does when it is applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetKind {
    /// The window's colours now, as a theme of the user's own, which the window then uses.
    SaveNew,
    /// Another theme file, copied into the themes folder and chosen for its appearance.
    Import,
    /// The theme in use, written to a new file.
    Export,
    /// A new agent tool, added at the end of `agents`.
    AddAgent,
}

impl SheetKind {
    /// The sheet's fields, in order: what each asks for.
    pub fn fields(self) -> &'static [&'static str] {
        match self {
            SheetKind::SaveNew => &["Name", "File name"],
            SheetKind::Import => &["Source file", "File name"],
            SheetKind::Export => &["Destination file"],
            SheetKind::AddAgent => &["Name", "Command"],
        }
    }
}

/// An open sheet: what it does, and its fields' text as typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    pub kind: SheetKind,
    pub values: Vec<String>,
}

/// The list a row's Remove button takes its item out of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removes {
    /// `agents`: an agent tool.
    Agent,
    /// `restore_programs`: a program to start again after a restart.
    Program,
}

/// A button of a row of buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    /// Opens the sheet of that kind.
    OpenSheet(SheetKind),
    /// Carries out the open theme file sheet.
    Apply,
    /// Closes the open sheet.
    Cancel,
    /// Adds the tool the Add agent editor names.
    AddAgent,
    /// Takes the item at this place out of its list: an agent tool, or a program to start again after a restart.
    Remove(Removes, usize),
    /// Opens the settings file, where a language server's command is set (Settings > Editor).
    OpenFile,
    /// One of Accounts & models' buttons and switches.
    Account(pages::accounts::Action),
    /// Shows another page of Settings (a Light window's notes open Settings > Servers).
    OpenPage(Page),
    /// One of Settings > Servers' buttons and switches.
    Server(pages::servers::ServerButton),
    /// Writes the usual command of the agent tool at `place` into its empty Resume command, or with `own` into Resume
    /// this pane's conversation, and puts the keyboard there.
    Fill { place: usize, own: bool },
    /// Opens Settings > Agents with the keyboard in the Resume command of the agent tool at this place.
    SetInAgents(usize),
}

/// One row of a list: what it shows and the value choosing it stores.
pub struct ListItem {
    pub label: SharedString,
    pub value: Value,
    /// The row the setting has now (or the one highlighted while the arrows preview).
    pub checked: bool,
    /// A colour shown at the row's start: the scheme's background.
    pub swatch: Option<[u8; 4]>,
    /// A theme's card: a list of cards is drawn as a grid of them instead of rows.
    pub card: Option<Face>,
}

/// One setting of a page, drawn as a card.
pub struct Row {
    /// The config key the control writes; empty for a row that sets nothing (a shortcut on the Keys page).
    pub key: &'static str,
    /// The card's title, which is also the control's label in the record.
    pub label: SharedString,
    pub description: SharedString,
    /// The label of the group this row starts, drawn above its card.
    pub group: Option<&'static str>,
    pub control: RowControl,
    /// What choosing a value writes, when not just `key` set to it.
    pub writes: Option<Writes>,
    /// False for a row whose control shows the setting but cannot change it now; its description says why.
    pub enabled: bool,
    /// The record's group for the row's controls, when a gate names them by it (`color:<token>`).
    pub record_group: Option<&'static str>,
    /// A colour shown before the control (a colour token's swatch).
    pub swatch: Option<[u8; 4]>,
    /// A Reset button after the control, writing these settings: the row's value is changed from the theme's.
    pub reset: Option<Changes>,
    /// The field is one of the open sheet's, by place: its text is kept for Apply, not written.
    pub sheet_field: Option<usize>,
    /// A field of several lines (a system prompt): drawn as a text area, Enter adds a line and Ctrl+Enter or leaving
    /// the field writes it. The most characters it holds, for the count under it.
    pub multiline: Option<usize>,
    /// An agent tool's row has a Remove button for the tool at this place in `agents`.
    pub remove: Option<(Removes, usize)>,
    /// Landmarks over the row with fields of their own (an agent tool's `agent-tool-row`): name, index, fields.
    pub landmarks: Vec<(&'static str, u32, serde_json::Map<String, Value>)>,
    /// The row shows the user's own data (an agent tool, an AI help model or choice): it has no default, so no
    /// Reset, and Reset page to defaults leaves it alone.
    pub user_data: bool,
    /// A field's least and most value: typed text outside them is not stored, and the field keeps the setting.
    pub range: Option<(u64, u64)>,
    /// What the banner says when the field's text is not a number in `range`; None: "<label>: from A to B".
    pub range_problem: Option<&'static str>,
    /// The field takes a secret (a provider's key, an endpoint's token): drawn and recorded as dots unless shown,
    /// never written to the file; Accounts & models keeps what is typed for its buttons.
    pub secret: bool,
    /// A field's width, where it is not the Settings field width.
    pub field_width: Option<f32>,
    /// A row with a default the table of defaults does not hold under its key: whether it differs from it, the
    /// default as the row shows it, and what its Reset to default writes. Reset page to defaults leaves such rows
    /// alone (they are the user's own data) unless [`Row::page_reset`] is set.
    pub own_reset: Option<(bool, String, Changes)>,
    /// For a setting with a reset of its own: the name and value Reset page to defaults lists it by.
    pub page_reset: Option<(&'static str, String)>,
    /// The value the settings file stores for the row, where it is not what the control shows: a menu whose words
    /// name a value of another spelling ("Auto" for `auto`).
    pub stored: Option<Value>,
    /// The value the row shows, as text, where its control has none (a language server's row: its command).
    pub shown: Option<String>,
    /// A switch that shows the opposite of its key: checked while the key is false (AI features, whose key is
    /// post_ai). A click writes the key as the switch shows it now, which is its opposite after the click.
    pub inverted: bool,
    /// A state before the controls: a dot of this colour and its words (a provider card's "Key works · 3 models").
    pub status: Option<(Dot, String)>,
    /// The row is at least this high (a provider card's header).
    pub min_height: Option<f32>,
    /// A secret field that shows what was typed (after Show) instead of dots.
    pub secret_shown: bool,
    /// A switch whose click is this action rather than a write (a model switch on Accounts & models, which may be
    /// refused at the cap).
    pub action: Option<ButtonAction>,
    /// The control's label in the record, where it is not the row's title (a model switch: "<id> in Boltty's model
    /// lists").
    pub control_label: Option<SharedString>,
    /// A field that fills its row's width instead of the Settings field width (Accounts & models' fields, which
    /// take a line of their own in a narrow window).
    pub fill: bool,
    /// What an empty text area says it is for, drawn in the muted colour inside it.
    pub placeholder: Option<SharedString>,
    /// Buttons that act on the row's field (a provider key's Show and Save key): the field then sits under the
    /// row's words at their full width, with these at its end on the same line.
    pub field_buttons: Vec<(SharedString, ButtonAction)>,
    /// A fold chevron at the row's right end (a provider card's header): its label, whether what it folds is open
    /// (the chevron points down) or folded (right), and what pressing it does.
    pub chevron: Option<(SharedString, bool, ButtonAction)>,
    /// A small button by an empty field that writes a text into it: beside the field, or under it when the two do not
    /// fit side by side. Gone while the field holds anything, also what is still being typed.
    pub fill_button: Option<(SharedString, ButtonAction)>,
    /// The row is part of a card.
    pub card: Option<CardPart>,
    /// Boxes under the row, each naming something the row does not cover, with a small button.
    pub notes: Vec<Note>,
}

/// A row's place in a card that several rows make together (an agent tool's): its label stands left of its field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardPart {
    /// The card's first row: its title and Remove on a line of their own, then its field under this label.
    Head(&'static str),
    /// A row further down, whose title is its field's label.
    Middle,
    /// The last one.
    Last,
}

/// Whether a line parts `row` from the one above it: not within a card, nor between a card and the words that lead to it.
fn parted(above: &Row, row: &Row) -> bool {
    match row.card {
        None => true,
        Some(CardPart::Head(_)) => above.card.is_some(),
        Some(CardPart::Middle | CardPart::Last) => false,
    }
}

/// A box under a row: what it is about, what it says of it, and its button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub about: String,
    pub says: &'static str,
    pub button: &'static str,
    pub action: ButtonAction,
}

/// The colour of a state's dot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    Grey,
    Green,
    Yellow,
    Red,
}

impl Dot {
    /// The record's word for it.
    pub fn word(self) -> &'static str {
        match self {
            Dot::Grey => "grey",
            Dot::Green => "green",
            Dot::Yellow => "yellow",
            Dot::Red => "red",
        }
    }
}

/// A row's control, with its value now.
// Every kind is laid out here; the pages that have a slider or shortcuts are the ones to construct those.
#[allow(dead_code)]
pub enum RowControl {
    /// On or off; a click writes the other.
    Switch { on: bool },
    /// One option of several: each option's text and the value it stores; `chosen` is the one the setting has
    /// now, if any.
    Segments {
        options: Vec<(SharedString, Value)>,
        chosen: Option<usize>,
    },
    /// Text typed in place: `text` is the setting now as the field shows it; Enter (or leaving the field) writes
    /// what `parse` makes of the typed text, Escape puts the setting's text back.
    Field { text: String, parse: Parse },
    /// A value along a track: a click at a share of the track's width sets `min + share x (max - min)`, the arrows
    /// move it by `step`; the value written is rounded to the step.
    Slider {
        value: f64,
        min: f64,
        max: f64,
        step: f64,
    },
    /// No control: a sentence in its place, saying why there is none.
    Says(SharedString),
    /// No control: the keys that do the row's command, shown at the card's right end (the Keys page).
    Keys(SharedString),
    /// A list of rows under the card's title, in the record's group `group`; a click chooses one.
    List {
        group: &'static str,
        items: Vec<ListItem>,
    },
    /// Buttons side by side.
    Buttons(Vec<(SharedString, ButtonAction)>),
    /// A button showing the setting's value that opens a menu of the values to choose from (the terminal font).
    Menu { text: SharedString },
    /// A number with − and + beside it, `step` at a time, kept within `min..=max`.
    Stepper {
        value: f32,
        min: f32,
        max: f32,
        step: f32,
    },
}

// The constructors and parsers below are the pages' kit; each page uses the ones its rows need.
#[allow(dead_code)]
impl Row {
    fn new(
        key: &'static str,
        label: impl Into<SharedString>,
        description: impl Into<SharedString>,
        control: RowControl,
    ) -> Self {
        Row {
            key,
            label: label.into(),
            description: description.into(),
            group: None,
            control,
            writes: None,
            enabled: true,
            record_group: None,
            swatch: None,
            reset: None,
            sheet_field: None,
            multiline: None,
            remove: None,
            landmarks: Vec::new(),
            user_data: false,
            range: None,
            range_problem: None,
            secret: false,
            field_width: None,
            own_reset: None,
            page_reset: None,
            stored: None,
            shown: None,
            inverted: false,
            status: None,
            min_height: None,
            secret_shown: false,
            action: None,
            control_label: None,
            fill: false,
            placeholder: None,
            field_buttons: Vec::new(),
            chevron: None,
            fill_button: None,
            notes: Vec::new(),
            card: None,
        }
    }

    /// The row as part of a card, its description as its field's tooltip.
    #[must_use]
    pub fn card(mut self, part: CardPart) -> Self {
        self.card = Some(part);
        self.fill = true;
        self
    }

    /// A row with a sentence where its control would be.
    pub fn says(key: &'static str, label: impl Into<SharedString>, says: impl Into<SharedString>) -> Self {
        Self::new(key, label, "", RowControl::Says(says.into()))
    }

    /// The button that fills the row's empty field.
    #[must_use]
    pub fn fill_button(mut self, button: Option<(SharedString, ButtonAction)>) -> Self {
        self.fill_button = button;
        self
    }

    /// Boxes under the row.
    #[must_use]
    pub fn notes(mut self, notes: Vec<Note>) -> Self {
        self.notes = notes;
        self
    }

    /// What the row's text area says while it is empty.
    #[must_use]
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = Some(text.into());
        self
    }

    /// Buttons at the end of the row's field, which then sits under the row's words at their full width.
    #[must_use]
    pub fn field_buttons(mut self, buttons: Vec<(SharedString, ButtonAction)>) -> Self {
        self.field_buttons = buttons;
        self
    }

    /// A fold chevron at the row's right end: `label`, whether it is open, and its action.
    #[must_use]
    pub fn chevron(mut self, label: impl Into<SharedString>, open: bool, action: ButtonAction) -> Self {
        self.chevron = Some((label.into(), open, action));
        self
    }

    /// A switch for a true-or-false key that it shows the opposite of: `on` is what the switch shows (true while the
    /// key is false).
    pub fn inverted_switch(
        key: &'static str,
        label: impl Into<SharedString>,
        description: impl Into<SharedString>,
        on: bool,
    ) -> Self {
        let mut row = Self::new(key, label, description, RowControl::Switch { on });
        row.inverted = true;
        row
    }

    /// The value the settings file stores for this row, where the control shows something else (a menu's words, a
    /// theme the arrows preview).
    pub fn stores(mut self, value: Value) -> Self {
        self.stored = Some(value);
        self
    }

    /// The value the row shows, as text, where its control shows none (a row of buttons).
    #[must_use]
    pub fn shows(mut self, text: impl Into<String>) -> Self {
        self.shown = Some(text.into());
        self
    }

    /// A list of rows to choose from, each with the value it stores.
    pub fn list(
        key: &'static str,
        label: impl Into<SharedString>,
        description: impl Into<SharedString>,
        group: &'static str,
        items: Vec<ListItem>,
    ) -> Self {
        Self::new(key, label, description, RowControl::List { group, items })
    }

    /// A row of buttons that set nothing themselves.
    pub fn buttons(
        label: impl Into<SharedString>,
        description: impl Into<SharedString>,
        buttons: Vec<(SharedString, ButtonAction)>,
    ) -> Self {
        Self::new("", label, description, RowControl::Buttons(buttons))
    }

    /// A button with the setting's value now that opens the menu of values to choose from.
    pub fn menu(
        key: &'static str,
        label: impl Into<SharedString>,
        description: impl Into<SharedString>,
        text: impl Into<SharedString>,
    ) -> Self {
        Self::new(
            key,
            label,
            description,
            RowControl::Menu { text: text.into() },
        )
    }

    /// A stepper: the value now with − and + beside it, kept within `range`.
    pub fn stepper(
        key: &'static str,
        label: impl Into<SharedString>,
        description: impl Into<SharedString>,
        value: f32,
        range: (f32, f32),
    ) -> Self {
        Self::new(
            key,
            label,
            description,
            RowControl::Stepper {
                value,
                min: range.0,
                max: range.1,
                step: 1.0,
            },
        )
    }

    /// A stepper's step, where it is not one.
    #[must_use]
    pub fn step(mut self, by: f32) -> Self {
        if let RowControl::Stepper { step, .. } = &mut self.control {
            *step = by;
        }
        self
    }

    /// The row shows the user's own data: no default, no Reset.
    #[must_use]
    pub fn user_data(mut self) -> Self {
        self.user_data = true;
        self
    }

    /// A field's least and most value.
    #[must_use]
    pub fn within(mut self, least: u64, most: u64) -> Self {
        self.range = Some((least, most));
        self
    }

    /// As [`Row::within`], with the banner's words for a text that is not a number from `least` to `most`.
    #[must_use]
    pub fn within_saying(mut self, least: u64, most: u64, problem: &'static str) -> Self {
        self.range = Some((least, most));
        self.range_problem = Some(problem);
        self
    }

    /// The field is a text area holding at most `most` characters.
    #[must_use]
    pub fn text_area(mut self, most: usize) -> Self {
        self.multiline = Some(most);
        self
    }

    /// The field takes a secret, never shown, written or recorded.
    #[must_use]
    pub fn secret(mut self) -> Self {
        self.secret = true;
        self
    }

    /// The row's own Reset to default ([`Row::own_reset`]): whether it differs from its default, the default as the
    /// row shows it, and what the reset writes.
    #[must_use]
    pub fn own_reset(
        mut self,
        changed: bool,
        default_shown: impl Into<String>,
        changes: Changes,
    ) -> Self {
        self.own_reset = Some((changed, default_shown.into(), changes));
        self
    }

    /// Reset page to defaults takes this row's own reset too, listing it as `name` with `value` as what it is now.
    #[must_use]
    pub fn reset_with_page(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.page_reset = Some((name, value.into()));
        self
    }

    /// A field's width.
    #[must_use]
    pub fn field_width(mut self, width: f32) -> Self {
        self.field_width = Some(width);
        self
    }

    /// The record's group for the row's controls.
    #[must_use]
    pub fn record_group(mut self, group: &'static str) -> Self {
        self.record_group = Some(group);
        self
    }

    /// A colour shown before the control.
    #[must_use]
    pub fn swatch(mut self, colour: [u8; 4]) -> Self {
        self.swatch = Some(colour);
        self
    }

    /// A Reset button after the control, writing `changes`.
    #[must_use]
    pub fn reset(mut self, changes: Changes) -> Self {
        self.reset = Some(changes);
        self
    }

    /// The field belongs to the open sheet, at this place.
    #[must_use]
    pub fn sheet_field(mut self, place: usize) -> Self {
        self.sheet_field = Some(place);
        self
    }

    /// A Remove button for the agent tool at `place` in `agents`.
    #[must_use]
    pub fn removable(mut self, place: usize) -> Self {
        self.remove = Some((Removes::Agent, place));
        self
    }

    /// A Remove button for the item at `place` of the list `list`.
    #[must_use]
    pub fn removes(mut self, list: Removes, place: usize) -> Self {
        self.remove = Some((list, place));
        self
    }

    /// A switch for a setting that is true or false.
    pub fn switch(
        key: &'static str,
        label: impl Into<SharedString>,
        description: impl Into<SharedString>,
        on: bool,
    ) -> Self {
        Self::new(key, label, description, RowControl::Switch { on })
    }

    /// Segments for a setting with a few values: each option's text and the value it stores, and the value the
    /// setting has now, which checks the option that stores it.
    pub fn segments(
        key: &'static str,
        label: impl Into<SharedString>,
        description: impl Into<SharedString>,
        options: &[(&str, Value)],
        now: &Value,
    ) -> Self {
        let chosen = options.iter().position(|(_, value)| value == now);
        let options = options
            .iter()
            .map(|(text, value)| (SharedString::from(text.to_string()), value.clone()))
            .collect();
        Self::new(
            key,
            label,
            description,
            RowControl::Segments { options, chosen },
        )
    }

    /// A field: the setting's text now, and how typed text becomes its value ([`whole_number`], [`number`],
    /// [`text`], or a function of the page's own).
    pub fn field(
        key: &'static str,
        label: impl Into<SharedString>,
        description: impl Into<SharedString>,
        now: impl Into<String>,
        parse: Parse,
    ) -> Self {
        Self::new(
            key,
            label,
            description,
            RowControl::Field {
                text: now.into(),
                parse,
            },
        )
    }

    /// A slider over `min..=max` in steps of `step`, at the setting's value now.
    pub fn slider(
        key: &'static str,
        label: impl Into<SharedString>,
        description: impl Into<SharedString>,
        now: f64,
        range: (f64, f64),
        step: f64,
    ) -> Self {
        Self::new(
            key,
            label,
            description,
            RowControl::Slider {
                value: now,
                min: range.0,
                max: range.1,
                step,
            },
        )
    }

    /// A row that sets nothing and shows the keys of a command.
    pub fn keys(
        label: impl Into<SharedString>,
        description: impl Into<SharedString>,
        keys: impl Into<SharedString>,
    ) -> Self {
        Self::new("", label, description, RowControl::Keys(keys.into()))
    }

    /// The row carries the landmark `name` (index `index`) with these fields, measured over the whole row.
    #[must_use]
    pub fn landmark(
        mut self,
        name: &'static str,
        index: u32,
        fields: serde_json::Map<String, Value>,
    ) -> Self {
        self.landmarks.push((name, index, fields));
        self
    }

    /// The row starts a group with this label.
    #[must_use]
    pub fn in_group(mut self, label: &'static str) -> Self {
        self.group = Some(label);
        self
    }

    /// The row's control is drawn disabled and changes nothing.
    #[must_use]
    pub fn locked(mut self) -> Self {
        self.enabled = false;
        self
    }

    /// What choosing a value writes, in place of the row's key set to it (a row that writes two keys, or a value
    /// that depends on another setting).
    #[must_use]
    pub fn writes(mut self, writes: impl Fn(&Value) -> Changes + 'static) -> Self {
        self.writes = Some(Rc::new(writes));
        self
    }

    /// The settings the row writes for a chosen value.
    fn changes(&self, value: Value) -> Changes {
        match &self.writes {
            Some(writes) => writes(&value),
            None => vec![(self.key, Some(value))],
        }
    }

    /// The value the row shows, as text: `on` or `off` for a switch, the number, the option's or the menu's words.
    /// A secret shows nothing.
    pub fn value_text(&self) -> String {
        if let Some(shown) = &self.shown {
            return shown.clone();
        }
        match &self.control {
            RowControl::Switch { on } => if *on { "on" } else { "off" }.to_owned(),
            RowControl::Segments { options, chosen } => chosen
                .and_then(|chosen| options.get(chosen))
                .map(|(text, _)| text.to_string())
                .unwrap_or_default(),
            RowControl::Field { .. } if self.secret => String::new(),
            RowControl::Field { text, .. } => text.clone(),
            RowControl::Slider { value, .. } => format!("{value}"),
            RowControl::Menu { text } => text.to_string(),
            RowControl::Stepper { value, .. } => number_text(*value),
            RowControl::List { items, .. } => items
                .iter()
                .find(|item| item.checked)
                .map(|item| item.label.to_string())
                .unwrap_or_default(),
            RowControl::Says(says) => says.to_string(),
            RowControl::Keys(_) | RowControl::Buttons(_) => String::new(),
        }
    }

    /// The value the row shows as the settings file stores it, where it has one.
    fn value(&self) -> Option<Value> {
        if let Some(stored) = &self.stored {
            return Some(stored.clone());
        }
        match &self.control {
            RowControl::Switch { on } => Some(json!(*on != self.inverted)),
            RowControl::Segments { options, chosen } => chosen
                .and_then(|chosen| options.get(chosen))
                .map(|(_, value)| value.clone()),
            RowControl::Field { text, parse } => parse(text).ok(),
            RowControl::Slider { value, .. } => Some(json!(value)),
            RowControl::Menu { text } => Some(json!(text.to_string())),
            // A whole number is stored whole (50, not 50.0), as the settings file holds it.
            RowControl::Stepper { value, .. } if value.fract() == 0.0 => Some(json!(*value as i64)),
            RowControl::Stepper { value, .. } => Some(json!(f64::from(*value))),
            RowControl::List { items, .. } => items
                .iter()
                .find(|item| item.checked)
                .map(|item| item.value.clone()),
            RowControl::Keys(_) | RowControl::Buttons(_) | RowControl::Says(_) => None,
        }
    }

    /// Whether the row has a default to go back to: a setting of its own that can be changed now, not the user's
    /// data, a secret, a colour token (which has its own Reset) or a theme sheet's field.
    fn resettable(&self) -> bool {
        !self.key.is_empty()
            && !self.user_data
            && !self.secret
            && self.enabled
            && self.reset.is_none()
            && self.swatch.is_none()
            && self.sheet_field.is_none()
            && !matches!(self.control, RowControl::Keys(_) | RowControl::Buttons(_) | RowControl::Says(_))
    }

    /// The value `value` (as the file stores it) shown as this row shows its own: the option's or the list item's
    /// words, `on` or `off`, the number. A default left out of the file (null) shows as the list's first item, the
    /// one that follows the window theme.
    fn shown_for(&self, value: &Value) -> String {
        match &self.control {
            RowControl::Switch { .. } => if (value.as_bool() == Some(true)) != self.inverted {
                "on"
            } else {
                "off"
            }
            .to_owned(),
            RowControl::Segments { options, .. } => options
                .iter()
                .find(|(_, option)| same(option, value))
                .map(|(text, _)| text.to_string())
                .unwrap_or_default(),
            RowControl::List { items, .. } if value.is_null() => items
                .first()
                .map(|item| item.label.to_string())
                .unwrap_or_default(),
            // The editor's font and size follow the terminal's while the file leaves them out.
            _ if value.is_null() => pages::editor::SAME_AS_TERMINAL.to_owned(),
            RowControl::List { items, .. } => items
                .iter()
                .find(|item| same(&item.value, value))
                .map(|item| item.label.to_string())
                .unwrap_or_else(|| value.as_str().unwrap_or_default().to_owned()),
            _ => match value {
                Value::String(text) => text.clone(),
                Value::Number(number) => number
                    .as_f64()
                    .map_or_else(String::new, |n| number_text(n as f32)),
                Value::Array(items) => items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" "),
                other => other.to_string(),
            },
        }
    }
}

/// Two stored values are the same setting: numbers by their value (16 and 16.0 alike), anything else exactly.
fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-6,
        _ => a == b,
    }
}

/// A row's default, from `config::DEFAULTS`: the table's entry, and the default as the row shows it.
pub type RowDefault = (Option<&'static SettingDefault>, String);

/// What a reset writes: the setting's keys taken out of the file, so a later Boltty with a new default gives it.
fn reset_changes(setting: &SettingDefault) -> Changes {
    std::iter::once(setting.key)
        .chain(setting.also.iter().copied())
        .map(|key| (key, None))
        .collect()
}

/// A field's text as a whole number of at least zero.
pub fn whole_number(text: &str) -> Result<Value, String> {
    text.trim()
        .parse::<u64>()
        .map(|number| json!(number))
        .map_err(|_| format!("\u{201c}{}\u{201d} is not a whole number", text.trim()))
}

/// A field's text as a list of program names, separated by spaces or commas.
pub fn program_names(text: &str) -> Result<Value, String> {
    let names: Vec<&str> = text
        .split([' ', ','])
        .filter(|name| !name.is_empty())
        .collect();
    match names
        .iter()
        .find(|name| !boltty_state::config::valid_program_name(name))
    {
        Some(name) => Err(format!(
            "\u{201c}{name}\u{201d} is not a program name (15 characters at most)"
        )),
        None => Ok(json!(names)),
    }
}

/// A field's text as a number; a whole one is stored without a fraction.
#[allow(dead_code)] // for the pages whose fields hold such values
pub fn number(text: &str) -> Result<Value, String> {
    let number = text
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
        .ok_or_else(|| format!("\u{201c}{}\u{201d} is not a number", text.trim()))?;
    Ok(if number.fract() == 0.0 && number.abs() < 1e15 {
        json!(number as i64)
    } else {
        json!(number)
    })
}

/// A field's text as it was typed.
#[allow(dead_code)] // for the pages whose fields hold such values
pub fn text(text: &str) -> Result<Value, String> {
    Ok(json!(text))
}

/// A number as a field shows it: as short as it reads, a whole one without a fraction (`1`, `1.25`, `14.67`).
#[allow(dead_code)] // for the pages whose fields hold such values
pub fn number_text(value: f32) -> String {
    format!("{value}")
}

/// A value rounded to a step and to six places, so a step of 0.01 writes 0.8 and not 0.8000000000000002.
fn on_step(value: f64, step: f64) -> f64 {
    let stepped = if step > 0.0 {
        (value / step).round() * step
    } else {
        value
    };
    (stepped * 1e6).round() / 1e6
}

/// The instance name and field of a server instance's own setting, keyed `instance:NAME:FIELD` (Settings > Servers).
pub fn instance_key(key: &str) -> Option<(&str, &str)> {
    let rest = key.strip_prefix("instance:")?;
    rest.split_once(':')
}

/// The record's group of a segmented row, `row:KEY`. Group names live as long as the window, so each is made once.
fn row_group(key: &'static str) -> &'static str {
    thread_local! {
        static NAMES: RefCell<HashMap<&'static str, &'static str>> = RefCell::default();
    }
    NAMES.with(|names| {
        *names
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| Box::leak(format!("row:{key}").into_boxed_str()))
    })
}

/// What a control of the Settings window asks of the window that holds it.
pub enum Request {
    Page(Page),
    Store(Changes),
    /// A click on the field of row `index`: it takes the keyboard and starts an edit.
    Edit(usize),
    /// The mouse or an input method did something to the text of row `index`'s field.
    Typed(usize, Told),
    /// The same in the sign-in dialog's paste field.
    Pasted(Told),
    /// A click on the slider of row `index`, at the pointer.
    Slide(usize),
    /// The wheel over the body, in logical px down, and whether it was a wheel notch (which glides).
    Scroll(f32, bool),
    /// A click on item `item` of the list of row `row`.
    Choose(usize, usize),
    /// A click on a button of a row of buttons.
    Button(ButtonAction),
    /// Close, or a click on the dim layer outside the panel.
    Close,
    /// Open settings file: the settings file in an editor pane.
    OpenFile,
    /// A click on the menu button of row `row`: the window opens the menu of its values (the terminal fonts, AI
    /// help's models).
    Menu(usize),
    /// Reset to default on row `row`.
    ResetRow(usize),
    /// Reset page to defaults: the window asks first (the popover `reset-confirm`).
    ResetPage,
}

/// How a control's action reaches the window that holds Settings.
pub type Host = Rc<dyn Fn(Request, &mut Window, &mut App)>;

/// What a key did in Settings.
pub enum KeyOutcome {
    /// Not one of Settings' keys: it goes on to the focused control.
    Ignored,
    Taken,
    /// Escape with no edit open: Settings closes (Ctrl+, is the window's own key, which closes it too).
    Close,
    /// Settings to write (a committed field, a slider's arrow).
    Store(Changes),
    /// The window shows this theme while its row is highlighted, without saving it; None puts the saved one back.
    Preview(Option<String>),
}

/// A field's edit: the row, and what is typed in it.
struct Edit {
    row: usize,
    typing: Typing,
}

enum Typing {
    /// A row's one-line field.
    Line(TextField),
    /// A text area: the text as typed, and whether Ctrl+A selected all of it (typing then replaces it).
    Area { text: String, select_all: bool },
}

impl Edit {
    fn text(&self) -> String {
        match &self.typing {
            Typing::Line(field) => field.text(),
            Typing::Area { text, .. } => text.clone(),
        }
    }
}

/// A row's one-line field from one frame to the next, with the row it was made for.
struct Line {
    row: (&'static str, SharedString),
    field: TextField,
    secret: bool,
}

/// The Settings window's state, kept by the main window.
pub struct SettingsWindow {
    /// The settings file's store, or why there is none.
    store: Result<Settings, String>,
    open: bool,
    page: Page,
    /// How far the body is scrolled, in logical px: where it rests once a glide has ended.
    scroll: f32,
    /// The body's scroll as drawn, in device px, gliding to `scroll` after a wheel notch.
    glide: crate::smooth_scroll::Glide,
    /// A wheel notch moved `scroll` since the last frame: the next frame glides to it.
    wheel_glides: bool,
    /// The scroll the frame draws, in logical px on whole device px.
    drawn_scroll: f32,
    /// The body's box and the page's height as last laid out, for the most the body scrolls.
    body: Rc<Cell<Option<Bounds<Pixels>>>>,
    content_height: Rc<Cell<f32>>,
    /// Each row's box on the open page as last laid out, so the keyboard scrolls a focused control's whole row into
    /// view.
    row_boxes: Rc<RefCell<Vec<Option<Bounds<Pixels>>>>>,
    /// How many rows, group labels and dividers the last frame drew: their landmarks are written absent when a page
    /// with fewer of them, or none, takes their place.
    drawn: Drawn,
    /// The palette opened Settings this time (only the `settings-moves` planted fault tells it apart).
    from_palette: bool,
    /// The panel's own focus, which holds the keyboard while no control of it does.
    focus: FocusHandle,
    /// What had the keyboard when Settings opened.
    give_back: Option<FocusHandle>,
    /// Each field's focus, by its row's place on the page.
    fields: Vec<FocusHandle>,
    /// The one-line fields by row; None for a row without one.
    lines: Vec<Option<Line>>,
    /// A text area's scroll, by its row's place: the text scrolls to its end while it is typed in.
    areas: Vec<ScrollHandle>,
    /// Each theme card's focus and last drawn box, dark then light, by its place in the list.
    cards: [Vec<FocusHandle>; 2],
    card_boxes: CardBoxes,
    edit: Option<Edit>,
    /// The last change's failure, shown in the banner until the next change succeeds.
    problem: Option<String>,
    /// Why the last paste into a field was refused, in the banner until the next key.
    refused: Option<String>,
    /// Post-AI mode as the window applies it, and whether the server holds it on (see [`PageContext`]).
    post_ai: bool,
    post_ai_locked: bool,
    /// `pane_commands` as the session server applies it, which differs from the file's while a looser value waits.
    pane_commands_applied: Option<String>,
    without_handle: u64,
    /// The settings the file sets itself, read again after each change; the rows show this window's defaults for
    /// the rest.
    set_keys: Vec<String>,
    /// The themes to choose from, and the window theme's colour tokens now, from the window.
    themes: ThemeLists,
    theme_colors: Colors,
    /// The window's theme now, for the terminal colours the file leaves unset.
    terminal_theme: Theme,
    /// The Omarchy card, while Omarchy's colors.toml is there, and the mode its theme shows while the window
    /// follows it.
    omarchy: Option<crate::omarchy_follow::Card>,
    omarchy_mode: Option<Appearance>,
    /// The theme list a click chose in, and the row there the arrows have reached.
    cursor: Option<(Appearance, usize)>,
    /// The cursor's row is previewed in the window, not saved.
    previewing: bool,
    sheet: Option<Sheet>,
    faults: Faults,
    /// Accounts & models' own state: open cards, typed text, results.
    accounts: pages::accounts::AccountsPage,
    /// The rows' own landmarks drawn last frame, written absent when this frame draws none of them.
    marks: Vec<(&'static str, u32)>,
    /// The model editor has just opened: the body scrolls it into view once a frame has laid its rows out.
    reveal_editor: bool,
    /// The colour schemes imported next to the settings file, read again at each look at the file.
    imported_schemes: Vec<boltty_state::terminal_schemes::Scheme>,
    /// The window's server is the Light instance of this name.
    light: Option<String>,
    /// Settings > Servers' servers, open cards and lines (main_window/servers_page.rs keeps them).
    servers: pages::servers::ServersView,
}

impl SettingsWindow {
    /// Settings over the settings file at `path`; with none, Settings shows the defaults and says nothing can be
    /// saved.
    pub fn new(path: Option<PathBuf>, cx: &mut App) -> Self {
        let store = path
            .ok_or_else(|| "there is no settings file to save to".to_owned())
            .and_then(Settings::open);
        let graphite = boltty_state::themes::builtin("graphite-dark")
            .expect("the built-in Graphite theme loads");
        let imported_schemes = store
            .as_ref()
            .map(|store| boltty_state::terminal_schemes::imported(store.path()))
            .unwrap_or_default();
        SettingsWindow {
            store,
            open: false,
            page: Page::General,
            scroll: 0.0,
            glide: crate::smooth_scroll::Glide::default(),
            wheel_glides: false,
            drawn_scroll: 0.0,
            body: Rc::default(),
            content_height: Rc::default(),
            row_boxes: Rc::default(),
            drawn: Drawn::default(),
            from_palette: false,
            focus: cx.focus_handle(),
            give_back: None,
            fields: Vec::new(),
            lines: Vec::new(),
            areas: Vec::new(),
            cards: Default::default(),
            card_boxes: Rc::default(),
            edit: None,
            problem: None,
            refused: None,
            post_ai: false,
            post_ai_locked: false,
            pane_commands_applied: None,
            without_handle: 0,
            set_keys: Vec::new(),
            themes: ThemeLists::default(),
            theme_colors: graphite.colors.clone(),
            terminal_theme: graphite,
            omarchy: None,
            omarchy_mode: None,
            cursor: None,
            previewing: false,
            sheet: None,
            faults: Faults::default(),
            accounts: pages::accounts::AccountsPage::default(),
            marks: Vec::new(),
            reveal_editor: false,
            imported_schemes,
            light: None,
            servers: pages::servers::ServersView::default(),
        }
        .with_set_keys()
    }

    /// The themes to choose from and the window theme's colours now, after either changed.
    pub fn set_themes(
        &mut self,
        themes: ThemeLists,
        colors: Colors,
        omarchy: Option<crate::omarchy_follow::Card>,
        omarchy_mode: Option<Appearance>,
    ) {
        self.themes = themes;
        self.theme_colors = colors;
        self.omarchy = omarchy;
        self.omarchy_mode = omarchy_mode;
    }

    /// The window's theme, after it changed.
    pub fn set_terminal_theme(&mut self, theme: Theme) {
        self.terminal_theme = theme;
    }

    /// The page shown.
    pub fn page(&self) -> Page {
        self.page
    }

    /// Accounts & models' state, for the window's actions on it.
    pub fn accounts(&mut self) -> &mut pages::accounts::AccountsPage {
        &mut self.accounts
    }

    /// The model editor has opened: it is scrolled into view, its model's row through its last row.
    pub fn reveal_editor(&mut self) {
        self.reveal_editor = true;
    }

    /// Scrolls the editor opened in place (an AI help model's, or Add agent's) into view, from the boxes of a frame
    /// that laid it out; until one has, asks for another frame. An editor taller than the body shows from the row
    /// above it down.
    fn reveal(&mut self, window: &mut Window) {
        let rows = self.rows();
        let editors = [pages::agents::EDITOR_GROUP];
        let edited = self.edit.as_ref().map(|edit| edit.row).filter(|_| !self.adding_agent());
        let editor: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(index, row)| {
                edited == Some(*index) || row.record_group.is_some_and(|group| editors.contains(&group))
            })
            .map(|(index, _)| index)
            .collect();
        let (Some(&first), Some(&last)) = (editor.first(), editor.last()) else {
            self.reveal_editor = false;
            return;
        };
        let boxes = self.row_boxes.borrow().clone();
        let (Some(body), true) = (self.body.get(), boxes.len() == rows.len()) else {
            window.request_animation_frame();
            return;
        };
        let (Some(Some(top)), Some(Some(bottom))) =
            (boxes.get(first.saturating_sub(1)), boxes.get(last))
        else {
            window.request_animation_frame();
            return;
        };
        let top = f32::from(top.origin.y);
        let bottom = f32::from(bottom.origin.y + bottom.size.height);
        let body_top = f32::from(body.origin.y);
        let body_bottom = body_top + f32::from(body.size.height);
        let delta = if top < body_top || bottom - top > body_bottom - body_top {
            top - body_top
        } else if bottom > body_bottom {
            bottom - body_bottom
        } else {
            0.0
        };
        self.scroll = self.clamped(self.scroll + delta, window.scale_factor());
        self.reveal_editor = false;
        window.request_animation_frame();
    }

    /// The config key of row `row` of the page shown.
    pub fn row_key(&self, row: usize) -> Option<&'static str> {
        self.rows().get(row).map(|row| row.key)
    }

    /// The defaults table's entry for `key`. The planted `ligatures-default-on` gives Ligatures a default of on.
    fn default_of(&self, key: &str) -> Option<&'static SettingDefault> {
        static LIGATURES_ON: SettingDefault = SettingDefault {
            key: "font_ligatures",
            default: DefaultValue::Bool(true),
            range: boltty_state::config::Range::Free,
            also: &[],
            window: false,
        };
        if key == "font_ligatures" && self.faults.ligatures_default_on() {
            return Some(&LIGATURES_ON);
        }
        // The planted `smooth-row-default-off` gives Smooth scrolling a default of off.
        static SMOOTH_OFF: SettingDefault = SettingDefault {
            key: "smooth_scrolling",
            default: DefaultValue::Bool(false),
            range: boltty_state::config::Range::Free,
            also: &[],
            window: false,
        };
        if key == "smooth_scrolling" && self.faults.is("smooth-row-default-off") {
            return Some(&SMOOTH_OFF);
        }
        default_of(key)
    }

    /// Whether `row` differs from Boltty's default, with the default: None for a row with no entry in
    /// `config::DEFAULTS` (the user's own data, a colour token, a key binding). A default left out of the file
    /// (`DefaultValue::Unset`) is changed while the file sets the key.
    fn changed(&self, row: &Row) -> Option<(bool, RowDefault)> {
        if let Some((changed, shown, _)) = &row.own_reset {
            return Some((*changed, (None, shown.clone())));
        }
        if !row.resettable() {
            return None;
        }
        let setting = self.default_of(row.key)?;
        // On Omarchy, following it is Follow the system's default, which neither of the row's two options says. The
        // planted fault `omarchy-row-reset-shown-following` judges the row by its options there too.
        if row.key == "theme"
            && let Some(card) = &self.omarchy
            && !self.faults.is("omarchy-row-reset-shown-following")
        {
            return Some((!card.checked, (Some(setting), "Omarchy".to_owned())));
        }
        let default = setting.default.json();
        let changed = if setting.default == DefaultValue::Unset {
            self.set_keys.iter().any(|key| key == setting.key)
        } else {
            row.value().is_none_or(|value| !same(&value, &default))
        };
        Some((changed, (Some(setting), row.shown_for(&default))))
    }

    /// Reset to default on row `row`: the setting's keys taken out of the file. The planted `reset-keeps-value`
    /// fault writes the value shown instead.
    pub fn reset_row(&self, row: usize) -> Option<Changes> {
        let rows = self.rows();
        let row = rows.get(row)?;
        let (_, (setting, _)) = self.changed(row)?;
        if self.faults.reset_keeps_value() {
            return Some(vec![(row.key, row.value())]);
        }
        // The planted fault `corner-reset-writes-default` writes the default's value instead of taking the key out.
        if row.key == "corner_roundness" && self.faults.is("corner-reset-writes-default") {
            return Some(vec![(row.key, Some(json!("default")))]);
        }
        // The planted fault `logo-reset-writes-default` writes true instead of taking first_start_logo out.
        if row.key == "first_start_logo" && self.faults.is("logo-reset-writes-default") {
            return Some(vec![(row.key, Some(json!(true)))]);
        }
        // The planted fault `smooth-reset-writes-default` writes true instead of taking smooth_scrolling out.
        if row.key == "smooth_scrolling" && self.faults.is("smooth-reset-writes-default") {
            return Some(vec![(row.key, Some(json!(true)))]);
        }
        if row.key == "theme" && self.reset_must_write_omarchy() {
            let mut changes: Changes = vec![(row.key, Some(json!("omarchy")))];
            // The planted fault `omarchy-row-reset-drops-cards` takes the saved themes out with it.
            if self.faults.is("omarchy-row-reset-drops-cards") {
                changes.extend([("theme_dark", None), ("theme_light", None)]);
            }
            return Some(changes);
        }
        match (&row.own_reset, setting) {
            (Some(_), _) if self.faults.row_reset_whole_list() => {
                Some(vec![("language_servers", None)])
            }
            (Some((_, _, changes)), _) => Some(changes.clone()),
            (None, Some(setting)) => Some(reset_changes(setting)),
            (None, None) => None,
        }
    }

    /// Reset page to defaults: one line per changed row (its name, its value now and its default, as shown), and
    /// the settings it writes, the keys of every setting on the page taken out of the file. The user's own data
    /// stays (the planted `page-reset-clears-models` fault takes it out too).
    pub fn page_reset(&self) -> (Vec<(String, String, String)>, Changes) {
        let mut lines = Vec::new();
        let mut changes: Changes = Vec::new();
        let add = |change: (&'static str, Option<Value>), changes: &mut Changes| {
            if !changes.iter().any(|(key, _)| *key == change.0) {
                changes.push(change);
            }
        };
        for row in self.rows() {
            if let Some((changed, shown, own)) = &row.own_reset {
                if *changed && let Some((name, value)) = &row.page_reset {
                    lines.push(((*name).to_owned(), value.clone(), shown.clone()));
                    for change in own {
                        add(change.clone(), &mut changes);
                    }
                }
                continue;
            }
            if let Some((changed, (Some(setting), shown))) = self.changed(&row) {
                if changed {
                    lines.push((row.label.to_string(), row.value_text(), shown));
                }
                for change in reset_changes(setting) {
                    // The planted fault `corner-reset-writes-default` writes the default's value here too.
                    let change = if change.0 == "corner_roundness"
                        && self.faults.is("corner-reset-writes-default")
                    {
                        (change.0, Some(json!("default")))
                    } else {
                        change
                    };
                    add(change, &mut changes);
                }
            } else if row.user_data && !row.key.is_empty() && self.faults.page_reset_clears_models()
            {
                add((row.key, None), &mut changes);
            }
        }
        // The planted fault `servers-reset-wipes-list` takes Settings > Servers' list of servers out too, with their
        // profiles and drivers.
        if self.page == Page::Servers && self.faults.is("servers-reset-wipes-list") {
            add(("instances", None), &mut changes);
        }
        if self.faults.page_reset_clears_models() {
            let data: &[&'static str] = match self.page {
                Page::AiHelp => &["ai_models", "ai_default", "ai_ask_model", "ai_panel_model"],
                Page::Editor => &["language_servers"],
                Page::Agents => &["agents"],
                _ => &[],
            };
            for key in data {
                add((key, None), &mut changes);
            }
        }
        // The planted fault `page-reset-keeps-terminal-colors` leaves the terminal's colours in the file.
        if self.faults.is("page-reset-keeps-terminal-colors") {
            changes.retain(|(key, _)| *key != "terminal_colors");
        }
        // The planted fault `page-reset-clears-agents` takes the agent tools out with the page's settings.
        if self.page == Page::Agents && self.faults.is("page-reset-clears-agents") {
            add(("agents", None), &mut changes);
        }
        if self.faults.reset_page_all() {
            for setting in boltty_state::config::DEFAULTS {
                for change in reset_changes(setting) {
                    add(change, &mut changes);
                }
            }
        }
        if self.page == Page::Appearance {
            // The window colours have no entry in the table of defaults: the page's reset takes the overrides out
            // all the same (the planted fault `page-reset-keeps-window-colors` leaves them).
            if self.sets("colors") && !self.faults.is("page-reset-keeps-window-colors") {
                lines.push((
                    "Window colours".to_owned(),
                    "changed".to_owned(),
                    "the theme's".to_owned(),
                ));
                add(("colors", None), &mut changes);
            }
            // Following Omarchy is the default there, and terminal colours left in the file (the Terminal page's)
            // would read as a choice against it, so following is written down (the planted fault
            // `omarchy-reset-leaves` takes `theme` out as elsewhere).
            if self.omarchy.is_some()
                && self.sets("terminal_colors")
                && !self.faults.is("omarchy-reset-leaves")
            {
                changes.retain(|(key, _)| *key != "theme");
                changes.push(("theme", Some(json!("omarchy"))));
            }
        }
        (lines, changes)
    }

    /// Whether resetting Follow the system has to write that the window follows Omarchy. Following is the default
    /// there, but any other colour key left in the file would read as a choice against it. The planted
    /// `omarchy-row-reset-leaves` takes `theme` out as elsewhere, and `omarchy-row-reset-everywhere` writes
    /// following without Omarchy too.
    fn reset_must_write_omarchy(&self) -> bool {
        if self.faults.is("omarchy-row-reset-everywhere") {
            return true;
        }
        self.omarchy.is_some()
            && !self.faults.is("omarchy-row-reset-leaves")
            && boltty_state::omarchy::THEME_KEYS
                .iter()
                .any(|key| *key != "theme" && self.sets(key))
    }

    /// Whether the settings file sets `key` itself.
    fn sets(&self, key: &str) -> bool {
        self.set_keys.iter().any(|set| set == key)
    }

    /// Whether any row of the page shown differs from its default (Reset page to defaults shows then).
    fn page_changed(&self) -> bool {
        // Accounts & models holds only the user's own data: nothing to reset (the planted `reset-page-offered`
        // offers it anyway).
        if self.page == Page::Accounts {
            return self.faults.is("reset-page-offered");
        }
        self.page == Page::Appearance && self.sets("colors")
            || self
                .rows()
                .iter()
                .filter(|row| row.own_reset.is_none() || row.page_reset.is_some())
                .any(|row| self.changed(row).is_some_and(|(changed, _)| changed))
    }

    /// The planted faults the rows carry out.
    pub fn set_faults(&mut self, faults: Faults) {
        self.faults = faults;
    }

    /// A click on an item of a list row: the settings it writes. A theme list's row also becomes the one the arrows
    /// move from, and ends any preview.
    pub fn choose(&mut self, row: usize, item: usize) -> Option<Changes> {
        let rows = self.rows();
        let row_now = rows.get(row)?;
        let RowControl::List { group, items } = &row_now.control else {
            return None;
        };
        let value = items.get(item)?.value.clone();
        self.previewing = false;
        self.cursor = match *group {
            THEME_DARK_GROUP => Some((Appearance::Dark, item)),
            THEME_LIGHT_GROUP => Some((Appearance::Light, item)),
            _ => None,
        };
        Some(row_now.changes(value))
    }

    /// A button that opens a sheet: opens it, empty, or closes the open one.
    pub fn open_sheet(&mut self, kind: Option<SheetKind>) {
        self.edit = None;
        self.sheet = kind.map(|kind| Sheet {
            kind,
            values: vec![String::new(); kind.fields().len()],
        });
    }

    /// Puts the keyboard on the open sheet's first field, to type at once.
    pub fn focus_sheet(&mut self, window: &mut Window, cx: &mut App) {
        let first = self
            .rows()
            .iter()
            .position(|row| row.sheet_field == Some(0));
        let Some(index) = first else {
            return;
        };
        while self.fields.len() <= index {
            self.fields.push(cx.focus_handle());
        }
        window.focus(&self.fields[index].clone(), cx);
        // A sheet opened again starts empty, not with what was typed in it the last time.
        let rows = self.rows();
        self.refresh_lines(&rows);
        self.begin_edit(index);
    }

    /// Gives the keyboard to the field of the row whose key is `key` (Accounts & models' key field as its card
    /// opens), with an edit started on it.
    pub fn focus_field(&mut self, key: &str, window: &mut Window, cx: &mut App) {
        let Some(index) = self.rows().iter().position(|row| row.key == key) else {
            return;
        };
        while self.fields.len() <= index {
            self.fields.push(cx.focus_handle());
        }
        window.focus(&self.fields[index].clone(), cx);
        // The setting may have changed since the last frame: the edit starts with its text, not with what was drawn.
        let rows = self.rows();
        self.refresh_lines(&rows);
        self.begin_edit(index);
    }

    /// Whether the Agents page shows the Add agent editor.
    fn adding_agent(&self) -> bool {
        self.page == Page::Agents
            && self
                .sheet
                .as_ref()
                .is_some_and(|sheet| sheet.kind == SheetKind::AddAgent)
    }

    /// Done in the Add agent editor, the field being typed in included: the settings that add the tool, the editor
    /// closing; or None with the editor still open and the banner saying why.
    pub fn add_agent(&mut self) -> Option<Changes> {
        if !self.adding_agent() {
            return None;
        }
        if self
            .edit
            .as_ref()
            .is_some_and(|edit| self.sheet_place(edit.row).is_some())
        {
            self.commit();
        }
        let config = self
            .config()
            .cloned()
            .unwrap_or_else(Config::window_defaults);
        let sheet = self.sheet.as_ref()?;
        let (name, command) = (&sheet.values[0], &sheet.values[1]);
        match pages::agents::with_added(&config.agents, name, command, self.faults) {
            Err(why) => {
                self.problem = Some(why);
                None
            }
            Ok(list) => {
                self.sheet = None;
                // The planted fault `agent-add-not-written` closes the editor and writes nothing.
                (!self.faults.is("agent-add-not-written")).then(|| vec![("agents", Some(list))])
            }
        }
    }

    /// The settings that take the program to start again at `place` out.
    pub fn remove_program(&self, place: usize) -> Option<Changes> {
        let config = self
            .config()
            .cloned()
            .unwrap_or_else(Config::window_defaults);
        pages::sessions::without_program(&config.restore_programs, place)
            .map(|list| vec![("restore_programs", Some(list))])
    }

    /// Writes the usual command into an agent tool's empty field ([`ButtonAction::Fill`]).
    pub fn fill_agent(&self, place: usize, own: bool) -> Option<Changes> {
        let config = self.config()?;
        pages::agents::filled(&config.agents, place, own, self.faults).map(|list| vec![("agents", Some(list))])
    }

    /// Scrolls the field with the keyboard into view, from the boxes of the next frame.
    pub fn reveal_field(&mut self) {
        self.reveal_editor = true;
    }

    /// The settings that take the agent tool at `place` out.
    pub fn remove_agent(&self, place: usize) -> Option<Changes> {
        let config = self
            .config()
            .cloned()
            .unwrap_or_else(Config::window_defaults);
        pages::agents::without(&config.agents, place, self.faults)
            .map(|list| vec![("agents", Some(list))])
    }

    /// Ends the edit being typed, if any: the settings its field writes.
    pub fn finish_edit(&mut self) -> Option<Changes> {
        self.commit()
    }

    /// Apply on the open sheet: its kind and its fields' text, the one being typed in included; the sheet closes.
    pub fn take_sheet(&mut self) -> Option<Sheet> {
        if self
            .edit
            .as_ref()
            .is_some_and(|edit| self.sheet_place(edit.row).is_some())
        {
            self.commit();
        }
        self.sheet.take()
    }

    /// The place among the open sheet's fields of the field of row `row`, if it is one.
    fn sheet_place(&self, row: usize) -> Option<usize> {
        self.rows().get(row)?.sheet_field
    }

    /// The theme card with the keyboard: its list and place there.
    fn focused_card(&self, window: &Window) -> Option<(Appearance, usize)> {
        [Appearance::Dark, Appearance::Light]
            .into_iter()
            .find_map(|appearance| {
                let place = self.cards[card_set(appearance)]
                    .iter()
                    .position(|handle| handle.is_focused(window))?;
                (place < self.themes.list(appearance).len()).then_some((appearance, place))
            })
    }

    /// After a click chose a theme card while another card had the keyboard, the keyboard follows the click, so
    /// the arrows and Tab go on from the card chosen.
    pub fn follow_choice(&self, window: &mut Window, cx: &mut App) {
        if self.focused_card(window).is_some()
            && let Some((appearance, place)) = self.cursor
            && let Some(handle) = self.cards[card_set(appearance)].get(place)
        {
            window.focus(handle, cx);
        }
    }

    /// How many theme cards fit beside each other in the panel as it is now. Their miniatures line up with the
    /// rows' words, so the room round the outer cards reaches past them on both sides.
    fn card_columns(&self, window: &Window) -> usize {
        if self.faults.is("theme-narrow-six") {
            return t::THEME_COLUMNS;
        }
        let viewport = window.viewport_size();
        let scale = window.scale_factor();
        let panel = panel_place(
            f32::from(viewport.width),
            f32::from(viewport.height),
            crate::window_frame::bar_height(window),
            scale,
            self.faults.settings_fixed_size(),
        );
        let hair = t::hairline(scale);
        let words =
            panel.width - 2.0 * hair - t::SETTINGS_NAV_WIDTH - 2.0 * t::SETTINGS_PADDING_SIDE;
        let room = words + 2.0 * t::THEME_CARD_PADDING + t::THEME_CARD_GAP + 2.0 * hair;
        // Half a pixel to spare, so a room of exactly so many cards holds them whatever the rounding.
        let fit = ((room + 0.5) / (t::THEME_CARD_WIDTH + t::THEME_CARD_GAP)).floor() as usize;
        let most = if self.faults.is("theme-grid-five") {
            t::THEME_COLUMNS - 1
        } else {
            t::THEME_COLUMNS
        };
        fit.clamp(1, most)
    }

    /// The arrows, Home and End on the theme cards: the card they reach takes the keyboard and its theme is
    /// previewed (or, under the `preview-saves` planted fault, written). Left and Right go one card along, Up and
    /// Down one row, and none of them past either end. They start from the card with the keyboard, or after a click
    /// (which leaves the keyboard where it was) from the card clicked. None when the key is not for the cards.
    fn card_key(
        &mut self,
        key: Key,
        kit: &Kit,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<KeyOutcome> {
        if self.page != Page::Appearance
            || !matches!(
                key,
                Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End
            )
        {
            return None;
        }
        let (appearance, at) = match self.focused_card(window) {
            Some(card) => card,
            None if kit.focused_control(window).is_none() => self.cursor?,
            None => return None,
        };
        let count = self.themes.list(appearance).len();
        if at >= count {
            return None;
        }
        let columns = self.card_columns(window);
        let down = if self.faults.is("theme-down-one") {
            1
        } else {
            columns
        };
        let next = match key {
            Key::Left => at.saturating_sub(1),
            Key::Right => (at + 1).min(count - 1),
            Key::Up => at.checked_sub(columns).unwrap_or(at),
            Key::Down if at + down < count => at + down,
            Key::Down => at,
            Key::Home => 0,
            _ => count - 1,
        };
        let set = card_set(appearance);
        if let Some(handle) = self.cards[set].get(next) {
            window.focus(handle, cx);
        }
        self.show_card(set, next, window);
        if next == at {
            return Some(KeyOutcome::Taken);
        }
        let id = self.themes.list(appearance).get(next)?.id.clone();
        self.cursor = Some((appearance, next));
        if self.faults.preview_saves() {
            return Some(KeyOutcome::Store(self.theme_changes(appearance, &id)));
        }
        self.previewing = true;
        Some(KeyOutcome::Preview(Some(id)))
    }

    /// Scrolls the body so the card at `place` of set `set` is in view, from the boxes of the last frame.
    fn show_card(&mut self, set: usize, place: usize, window: &Window) {
        let card = self.card_boxes.borrow()[set].get(place).copied().flatten();
        if let (Some(card), Some(body)) = (card, self.body.get()) {
            let top = f32::from(card.origin.y);
            self.scroll_into(
                (top, top + f32::from(card.size.height)),
                body,
                window.scale_factor(),
            );
        }
    }

    /// Scrolls the body so the span from `top` to `bottom` lies inside it.
    fn scroll_into(&mut self, (top, bottom): (f32, f32), body: Bounds<Pixels>, scale: f32) {
        let body_top = f32::from(body.origin.y);
        let body_bottom = body_top + f32::from(body.size.height);
        let delta = if top < body_top {
            top - body_top
        } else if bottom > body_bottom {
            bottom - body_bottom
        } else {
            return;
        };
        self.scroll = self.clamped(self.scroll + delta, scale);
    }

    /// Where the theme the file saves for `appearance`, or the window's default where it names none, sits in its
    /// list.
    fn saved_place(&self, appearance: Appearance) -> Option<usize> {
        let config = crate::with_window_defaults(self.config()?, &|name| {
            self.set_keys.iter().any(|set| set == name)
        });
        let saved = match appearance {
            Appearance::Dark => &config.theme_dark,
            Appearance::Light => &config.theme_light,
        };
        self.themes
            .list(appearance)
            .iter()
            .position(|entry| entry.id == *saved)
    }

    /// What choosing theme `id` of `appearance` writes.
    fn theme_changes(&self, appearance: Appearance, id: &str) -> Changes {
        let file = self
            .config()
            .cloned()
            .unwrap_or_else(Config::window_defaults);
        pages::themes::theme_choice(&file, appearance, id)
    }

    /// Reads which settings the file sets, for a window just made.
    fn with_set_keys(mut self) -> Self {
        self.set_keys = self.keys_set();
        self
    }

    /// Post-AI mode as the window applies it, and whether the server holds it on until it restarts; the General
    /// page's switch and the Keys page follow it.
    /// Settings > Servers' servers, open cards and lines, for the window to change.
    pub fn servers(&mut self) -> &mut pages::servers::ServersView {
        &mut self.servers
    }

    /// The control id of server `place`'s card button `act` on the page shown now, where a popover opens beside it
    /// (the menu of More).
    pub fn server_button_id(&self, place: u8, act: pages::servers::ServerAct) -> Option<u32> {
        self.rows().iter().enumerate().find_map(|(index, row)| {
            let RowControl::Buttons(buttons) = &row.control else {
                return None;
            };
            buttons.iter().position(|(_, action)| {
                matches!(action, ButtonAction::Server(button) if button.place == place && button.act == act)
            })
            .map(|at| FIRST_OPTION_ID + OPTIONS_PER_ROW * index as u32 + at as u32)
        })
    }

    /// The window's server is the Light instance `name` (None: it is not Light).
    pub fn set_light(&mut self, name: Option<String>) {
        self.light = name;
    }

    pub fn set_post_ai(&mut self, applied: bool, locked: bool) {
        self.post_ai = applied;
        self.post_ai_locked = locked;
        // AI help goes from the section list; Settings showing it moves to General.
        if !Page::shown(applied && self.light.is_none(), self.faults).contains(&self.page) {
            self.page = Page::General;
            self.scroll = 0.0;
            self.edit = None;
        }
    }

    /// `pane_commands` as the session server applies it (the Sessions page shows it while the file asks for more).
    pub fn set_pane_commands_applied(&mut self, applied: Option<String>) {
        self.pane_commands_applied = applied;
    }

    /// How many sessions have a title and no handle, for the Session names row.
    pub fn set_without_handle(&mut self, count: u64) {
        self.without_handle = count;
    }

    /// Whether the server holds Post-AI on until it restarts.
    pub fn post_ai_locked(&self) -> bool {
        self.post_ai_locked
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The settings as the store holds them, if there is a store.
    pub fn config(&self) -> Option<&Config> {
        self.store.as_ref().ok().map(Settings::config)
    }

    /// Opens on the General page with the keyboard, remembering what had it; `from_palette` when the palette's
    /// Settings opened it.
    pub fn open(&mut self, from_palette: bool, window: &mut Window, cx: &mut App) {
        if self.open {
            return;
        }
        self.give_back = window.focused(cx);
        self.open = true;
        self.from_palette = from_palette;
        self.page = Page::General;
        self.scroll = 0.0;
        self.edit = None;
        window.focus(&self.focus, cx);
    }

    /// Closes, dropping an edit not committed, and gives the keyboard back to what had it at open.
    pub fn close(&mut self, window: &mut Window, cx: &mut App) {
        if !self.open {
            return;
        }
        self.open = false;
        self.edit = None;
        self.lines.clear();
        self.cursor = None;
        self.previewing = false;
        self.sheet = None;
        if let Some(handle) = self.give_back.take() {
            window.focus(&handle, cx);
        }
    }

    /// The rows of the page shown. A setting the file leaves out shows this window's own default, which is what
    /// the window draws with (the terminal's text and the interface font differ from the old window's).
    fn rows(&self) -> Vec<Row> {
        let file = self
            .config()
            .cloned()
            .unwrap_or_else(Config::window_defaults);
        let config =
            crate::with_window_defaults(&file, &|name| self.set_keys.iter().any(|set| set == name));
        self.page.rows(&PageContext {
            config: &config,
            post_ai: self.post_ai,
            post_ai_locked: self.post_ai_locked,
            pane_commands_applied: self.pane_commands_applied.as_deref(),
            without_handle: self.without_handle,
            themes: &self.themes,
            theme_colors: &self.theme_colors,
            terminal_theme: &self.terminal_theme,
            highlight: self.cursor.filter(|_| self.previewing),
            omarchy: self.omarchy.as_ref(),
            omarchy_mode: self.omarchy_mode,
            sheet: self.sheet.as_ref(),
            faults: self.faults,
            accounts: &self.accounts,
            file_servers: self
                .store
                .as_ref()
                .ok()
                .and_then(|store| store.document().get("language_servers")),
            imported_schemes: &self.imported_schemes,
            light: self.light.as_deref(),
            servers: &self.servers,
        })
    }

    /// Writes settings to the file; on success the settings before and after, for the window to apply.
    pub fn store(&mut self, changes: &[(&'static str, Option<Value>)]) -> Option<(Config, Config)> {
        let store = match self.store.as_mut() {
            Ok(store) => store,
            Err(why) => {
                self.problem = Some(format!("Not saved: {why}"));
                return None;
            }
        };
        let before = store.config().clone();
        // A server instance's own settings (Settings > Servers) are keyed `instance:NAME:FIELD` and live in that
        // instance's entry of the file's instance list; every other key is a top-level setting.
        let (own, top): (Vec<_>, Vec<_>) = changes.iter().cloned().partition(|(key, _)| instance_key(key).is_some());
        let written = own
            .into_iter()
            .try_for_each(|(key, value)| {
                let (name, field) = instance_key(key).expect("partitioned by instance_key");
                store.set_instance(name, field, value)
            })
            .and_then(|()| {
                if top.is_empty() {
                    Ok(store.config().clone())
                } else {
                    store.set_many(&top).cloned()
                }
            });
        match written {
            Ok(after) => {
                self.problem = None;
                self.set_keys = self.keys_set();
                Some((before, after))
            }
            Err(error) => {
                self.problem = Some(error);
                None
            }
        }
    }

    /// Shows a problem in the banner until the next change succeeds: for a setting the file took but the window
    /// could not apply.
    pub fn set_problem(&mut self, problem: String) {
        self.problem = Some(problem);
    }

    /// The sentence naming the keys in the settings file that Boltty ignores.
    pub fn unknown_notice(&self) -> Option<String> {
        self.store.as_ref().ok().and_then(Settings::unknown_notice)
    }

    /// The sentence saying that others can change the settings file.
    pub fn open_notice(&self) -> Option<String> {
        self.store.as_ref().ok().and_then(Settings::open_notice)
    }

    /// The settings file's current problem, as the window's notice says it.
    pub fn problem_notice(&self) -> Option<String> {
        self.store.as_ref().ok().and_then(Settings::problem_notice)
    }

    /// Looks at the settings file for a change made outside the window. `Some` with the settings before and
    /// after when it holds new valid settings; the bool is true when anything Settings shows changed, an imported
    /// colour scheme added, changed or taken away included.
    pub fn poll(&mut self) -> (Option<(Config, Config)>, bool) {
        let Ok(store) = self.store.as_mut() else {
            return (None, false);
        };
        let before = store.config().clone();
        let shown = store.error().map(str::to_owned);
        let schemes = boltty_state::terminal_schemes::imported(store.path());
        let (changed, shown) = match store.reload() {
            Ok(true) => {
                let after = store.config().clone();
                self.set_keys = self.keys_set();
                (Some((before, after)), true)
            }
            Ok(false) => (None, false),
            Err(_) => (None, store.error().map(str::to_owned) != shown),
        };
        let schemes_moved = schemes != self.imported_schemes;
        self.imported_schemes = schemes;
        (changed, shown || schemes_moved)
    }

    /// The banner's words: the last change's failure, else the settings file's own problem.
    fn banner(&self) -> Option<String> {
        self.refused.clone().or_else(|| self.problem.clone()).or_else(|| {
            self.store
                .as_ref()
                .ok()
                .and_then(|store| store.error().map(str::to_owned))
        })
    }

    pub fn show_page(&mut self, page: Page, window: &mut Window, cx: &mut App) {
        self.page = page;
        self.scroll = 0.0;
        self.edit = None;
        self.lines.clear();
        // The Add agent editor closes with its page; a theme file sheet stays open.
        if self
            .sheet
            .as_ref()
            .is_some_and(|sheet| sheet.kind == SheetKind::AddAgent)
        {
            self.sheet = None;
        }
        // A field or theme card of the page left behind may hold the keyboard; the panel takes it back.
        if self
            .fields
            .iter()
            .chain(self.cards.iter().flatten())
            .any(|handle| handle.is_focused(window))
        {
            window.focus(&self.focus, cx);
        }
    }

    /// The wheel over the body: scrolled by `delta` logical px, kept within the page and on whole device px. A wheel
    /// notch (`notch`) glides there, a touchpad's pixels move it at once. The planted `list-step-differs` makes a
    /// notch go twice as far.
    pub fn scroll_by(&mut self, delta: f32, notch: bool, scale: f32) {
        let delta = if notch && self.faults.is("list-step-differs") {
            2.0 * delta
        } else {
            delta
        };
        self.scroll = self.clamped(self.scroll + delta, scale);
        self.wheel_glides = notch;
    }

    /// The most the body scrolls, from the last layout.
    fn max_scroll(&self) -> f32 {
        let body = self
            .body
            .get()
            .map_or(0.0, |bounds| f32::from(bounds.size.height));
        (self.content_height.get() - body).max(0.0)
    }

    fn clamped(&self, scroll: f32, scale: f32) -> f32 {
        let scroll = scroll.clamp(0.0, self.max_scroll());
        (scroll * scale).round() / scale
    }

    /// A click on a field: the edit starts with the setting's text.
    pub fn begin_edit(&mut self, row: usize) {
        if self.edit.as_ref().is_some_and(|edit| edit.row == row) {
            return;
        }
        // Accounts & models' fields keep what was typed when another field takes over.
        if self
            .edit
            .as_ref()
            .and_then(|edit| {
                self.rows()
                    .get(edit.row)
                    .map(|row| row.key.starts_with("account."))
            })
            .unwrap_or(false)
        {
            self.commit();
        }
        // A sheet's field keeps what was typed in it when the next field takes over (it writes nothing).
        if self
            .edit
            .as_ref()
            .is_some_and(|edit| self.sheet_place(edit.row).is_some())
        {
            self.commit();
        }
        let rows = self.rows();
        let Some(shown) = rows.get(row).filter(|row| row.enabled) else {
            return;
        };
        let RowControl::Field { text, .. } = &shown.control else {
            return;
        };
        let typing = if shown.multiline.is_some() {
            Typing::Area { text: text.clone(), select_all: false }
        } else {
            Typing::Line(self.line(row, shown, text))
        };
        self.edit = Some(Edit { row, typing });
    }

    /// The one-line field of row `index`, made with `text` when the row had none.
    fn line(&mut self, index: usize, row: &Row, text: &str) -> TextField {
        if self.lines.len() <= index {
            self.lines.resize_with(index + 1, || None);
        }
        let key = (row.key, row.label.clone());
        let kept = self.lines[index].as_ref().filter(|line| line.row == key && line.secret == row.secret);
        if let Some(line) = kept {
            return line.field.clone();
        }
        let line = if row.secret { LineField::new(SECRET).secret() } else { LineField::new(LINE) };
        let field = TextField::new(line);
        field.set(text);
        self.lines[index] = Some(Line { row: key, field: field.clone(), secret: row.secret });
        field
    }

    /// Before a frame: every field no edit is open on shows its setting.
    fn refresh_lines(&mut self, rows: &[Row]) {
        for (index, row) in rows.iter().enumerate() {
            let RowControl::Field { text, .. } = &row.control else {
                continue;
            };
            if row.multiline.is_some() || self.edit.as_ref().is_some_and(|edit| edit.row == index) {
                continue;
            }
            let field = self.line(index, row, text);
            if field.text() != *text {
                field.set(text);
            }
        }
    }

    /// The mouse or an input method did `told` in the field of row `row`. A changed text is an edit: the settings
    /// to write are those of the edit it ends.
    pub fn field_told(&mut self, row: usize, told: Told) -> Option<Changes> {
        self.refused = None;
        match told {
            Told::Moved => None,
            Told::Refused(why) => {
                self.refused = Some(why);
                None
            }
            Told::Changed => self.move_edit(row),
        }
    }

    /// Starts an edit on row `row`; one open in another field ends, as leaving it does: its settings to write.
    pub fn move_edit(&mut self, row: usize) -> Option<Changes> {
        let other = self.edit.as_ref().is_some_and(|edit| edit.row != row);
        let left = if other { self.commit() } else { None };
        self.begin_edit(row);
        left
    }

    /// The edit's text, as the row's parse makes it a value: the settings to write, or None (the banner says why
    /// when the text is not a value).
    fn commit(&mut self) -> Option<Changes> {
        let edit = self.edit.take()?;
        let rows = self.rows();
        let row = rows.get(edit.row).filter(|row| row.enabled)?;
        let RowControl::Field { text, parse } = &row.control else {
            return None;
        };
        // Accounts & models keeps what is typed in its fields (keys, addresses, tokens) for its buttons; none of it
        // is a setting.
        if row.key.starts_with("account.") {
            self.accounts.typed.insert(row.key, edit.text());
            return None;
        }
        // A sheet's field keeps its text for Apply; nothing is written.
        if let Some(place) = row.sheet_field {
            if let Some(value) = self
                .sheet
                .as_mut()
                .and_then(|sheet| sheet.values.get_mut(place))
            {
                *value = edit.text();
            }
            return None;
        }
        // A secret is never written to the file; only Accounts & models' fields (above) take one.
        if row.secret {
            return None;
        }
        let typed = edit.text();
        if *text == typed {
            self.accounts.row_errors.remove(row.key);
            return None;
        }
        match parse(&typed) {
            Ok(value) => {
                self.accounts.row_errors.remove(row.key);
                // Out of range, nothing is stored and the field shows the setting again.
                if let Some((least, most)) = row.range
                    && !value
                        .as_u64()
                        .is_some_and(|number| (least..=most).contains(&number))
                {
                    let problem = row
                        .range_problem
                        .map_or_else(|| format!("{}: from {least} to {most}", row.label), str::to_owned);
                    // A page may say it under the row too (Settings > Servers' Terminals at most); a server's field
                    // then stays open with what was typed, to be put right.
                    self.accounts.row_errors.insert(row.key, problem.clone());
                    self.problem = Some(problem);
                    if row.key.starts_with("instance:") {
                        self.edit = Some(edit);
                    }
                    return None;
                }
                Some(row.changes(value))
            }
            Err(why) => {
                let problem = row
                    .range_problem
                    .map_or_else(|| format!("{}: {why}", row.label), str::to_owned);
                // The planted `field-overwrites-on-error` shows no error on the row.
                if !self.faults.is("field-overwrites-on-error") {
                    self.accounts.row_errors.insert(row.key, problem.clone());
                }
                self.problem = Some(problem);
                None
            }
        }
    }

    /// Called at the start of each frame: an edit whose field lost the keyboard (a click elsewhere) is committed.
    pub fn frame(&mut self, window: &Window) -> Option<Changes> {
        let row = self.edit.as_ref()?.row;
        let focused = self
            .fields
            .get(row)
            .is_some_and(|field| field.is_focused(window));
        if focused { None } else { self.commit() }
    }

    /// A click on a slider: the value at the pointer's place along its track, as the settings to write.
    pub fn slide(&self, row: usize, kit: &Kit, window: &Window) -> Option<Changes> {
        let rows = self.rows();
        let row_now = rows.get(row)?;
        let RowControl::Slider { min, max, step, .. } = row_now.control else {
            return None;
        };
        let bounds = kit.bounds_of(SCREEN, FIRST_ROW_ID + row as u32)?;
        let scale = window.scale_factor();
        // In device pixels, as the pointer lands: the track's first pixel is the least, its last the most.
        let left = (f32::from(bounds.origin.x) * scale).round();
        let right = ((f32::from(bounds.origin.x) + f32::from(bounds.size.width)) * scale).round();
        let pointer = f32::from(window.mouse_position().x) * scale;
        let share = f64::from(((pointer - left) / (right - left - 1.0).max(1.0)).clamp(0.0, 1.0));
        Some(row_now.changes(json!(on_step(min + share * (max - min), step))))
    }

    /// Keys while Settings is open, before the focused control's own: Ctrl+, and Escape close it (Escape first
    /// takes back an edit), Tab walks its controls and scrolls the one reached into view, and a field takes typing.
    pub fn key(
        &mut self,
        chord: Chord,
        typed: Option<&str>,
        kit: &Kit,
        window: &mut Window,
        cx: &mut App,
    ) -> KeyOutcome {
        let plain = !chord.mods.ctrl && !chord.mods.alt;
        self.refused = None;
        match chord.key {
            Key::Escape if plain => {
                // The Add agent editor closes at once, writing nothing.
                if self.adding_agent() {
                    self.sheet = None;
                    self.edit = None;
                    self.problem = None;
                    window.focus(&self.focus, cx);
                    return KeyOutcome::Taken;
                }
                if self.edit.take().is_some() {
                    return KeyOutcome::Taken;
                }
                // A preview is put back first; Settings stays open, and the keyboard on a card of that set goes
                // back to the saved theme's.
                if std::mem::take(&mut self.previewing) {
                    if let Some((appearance, _)) = self.cursor {
                        let saved = self.saved_place(appearance);
                        self.cursor = saved.map(|place| (appearance, place));
                        let held = self
                            .focused_card(window)
                            .is_some_and(|(list, _)| list == appearance);
                        if let Some(place) = saved.filter(|_| held)
                            && let Some(handle) = self.cards[card_set(appearance)].get(place)
                        {
                            window.focus(handle, cx);
                            self.show_card(card_set(appearance), place, window);
                        }
                    }
                    return KeyOutcome::Preview(None);
                }
                return KeyOutcome::Close;
            }
            Key::Tab if plain => {
                if !kit.focus_step(!chord.mods.shift, window, cx) {
                    kit.focus_first_control(window, cx);
                }
                self.scroll_to_focus(kit, window);
                return KeyOutcome::Taken;
            }
            // Ctrl+Page Down and Ctrl+Page Up open the next and the previous page of the section list.
            Key::PageDown | Key::PageUp
                if chord.mods.ctrl && !chord.mods.alt && !chord.mods.shift =>
            {
                let pages = Page::shown(self.post_ai && self.light.is_none(), self.faults);
                if let Some(at) = pages.iter().position(|page| *page == self.page) {
                    let next = if chord.key == Key::PageDown {
                        pages.get(at + 1)
                    } else {
                        at.checked_sub(1).and_then(|before| pages.get(before))
                    };
                    if let Some(next) = next {
                        self.show_page(*next, window, cx);
                    }
                }
                return KeyOutcome::Taken;
            }
            _ => {}
        }
        // The sign-in dialog's paste field keeps what is typed in it for the dialog's Continue.
        if self
            .accounts
            .paste_focus
            .as_ref()
            .is_some_and(|handle| handle.is_focused(window))
        {
            return self.paste_key(chord, typed, cx);
        }
        if let Some(row) = self
            .fields
            .iter()
            .position(|field| field.is_focused(window))
        {
            // Enter in a field of the Add agent editor is its Done.
            if chord.key == Key::Enter
                && !chord.mods.ctrl
                && !chord.mods.alt
                && self.adding_agent()
                && self.sheet_place(row).is_some()
            {
                let changes = self.add_agent();
                if self.sheet.is_none() {
                    window.focus(&self.focus, cx);
                }
                return changes.map_or(KeyOutcome::Taken, KeyOutcome::Store);
            }
            return self.field_key(row, chord, typed, cx);
        }
        // The theme cards: the arrows preview, Enter saves the theme they reached.
        if plain && !chord.mods.shift {
            if let Some(outcome) = self.card_key(chord.key, kit, window, cx) {
                return outcome;
            }
            if chord.key == Key::Enter && self.previewing {
                self.previewing = false;
                if let Some((appearance, place)) = self.cursor
                    && let Some(entry) = self.themes.list(appearance).get(place)
                {
                    return KeyOutcome::Store(self.theme_changes(appearance, &entry.id));
                }
            }
        }
        if let Some(step) = match chord.key {
            Key::Left | Key::Down if plain => Some(-1.0),
            Key::Right | Key::Up if plain => Some(1.0),
            _ => None,
        } && let Some((SCREEN, id, _)) = kit.focused_control(window)
            && let Some(changes) = self.step_slider(id, step)
        {
            return KeyOutcome::Store(changes);
        }
        KeyOutcome::Ignored
    }

    /// A key in the sign-in dialog's paste field: Enter asks for the code to be used, the rest is the field's.
    fn paste_key(&mut self, chord: Chord, typed: Option<&str>, cx: &mut App) -> KeyOutcome {
        if chord.key == Key::Enter {
            self.accounts.submit_paste = true;
            return KeyOutcome::Taken;
        }
        let typed = typed.filter(|_| !chord.mods.ctrl && !chord.mods.alt);
        match self.accounts.paste_line.act(Some(chord), typed, cx) {
            Some(told) => {
                self.accounts.paste_told(told);
                KeyOutcome::Taken
            }
            None => KeyOutcome::Ignored,
        }
    }

    /// A key in the field of row `row`.
    fn field_key(&mut self, row: usize, chord: Chord, typed: Option<&str>, cx: &mut App) -> KeyOutcome {
        let most = self.rows().get(row).and_then(|row| row.multiline);
        let area = most.is_some();
        // In a text area Enter adds a line; Ctrl+Enter writes it, as Enter does in a one-line field.
        if chord.key == Key::Enter && !chord.mods.alt && chord.mods.ctrl == area {
            return self.commit().map_or(KeyOutcome::Taken, KeyOutcome::Store);
        }
        if area && chord.key == Key::Enter && !chord.mods.ctrl && !chord.mods.alt {
            return if self.insert(row, "\n") {
                KeyOutcome::Taken
            } else {
                KeyOutcome::Ignored
            };
        }
        self.begin_edit(row);
        let (text, select_all) = match self.edit.as_mut().map(|edit| &mut edit.typing) {
            None => return KeyOutcome::Ignored,
            Some(Typing::Line(field)) => {
                let typed = typed.filter(|_| !chord.mods.ctrl && !chord.mods.alt);
                return match field.clone().act(Some(chord), typed, cx) {
                    Some(Told::Refused(why)) => {
                        self.refused = Some(why);
                        KeyOutcome::Taken
                    }
                    Some(_) => KeyOutcome::Taken,
                    None => KeyOutcome::Ignored,
                };
            }
            Some(Typing::Area { text, select_all }) => (text, select_all),
        };
        if chord.mods.ctrl && !chord.mods.alt && chord.key == Key::Char('a') {
            *select_all = true;
            return KeyOutcome::Taken;
        }
        if is_paste(chord) {
            let rule = most.map_or(LINE, Rule::area);
            self.refused = paste(text, select_all, &clipboard_text::read(cx), &rule).err();
            return KeyOutcome::Taken;
        }
        if chord.key == Key::Backspace {
            if std::mem::take(select_all) {
                text.clear();
            } else {
                text.pop();
            }
            return KeyOutcome::Taken;
        }
        match typed.filter(|_| !chord.mods.ctrl && !chord.mods.alt) {
            Some(typed) if self.insert(row, typed) => KeyOutcome::Taken,
            _ => KeyOutcome::Ignored,
        }
    }

    /// Text typed with a key the key table has no chord for (Space, and letters of other layouts), into the field
    /// that has the keyboard. True when a field took it.
    pub fn typed(&mut self, typed: &str, window: &Window, cx: &mut App) -> bool {
        if self
            .accounts
            .paste_focus
            .as_ref()
            .is_some_and(|handle| handle.is_focused(window))
        {
            if let Some(told) = self.accounts.paste_line.act(None, Some(typed), cx) {
                self.accounts.paste_told(told);
            }
            return true;
        }
        match self
            .fields
            .iter()
            .position(|field| field.is_focused(window))
        {
            Some(row) => {
                self.begin_edit(row);
                match self.edit.as_ref().map(|edit| &edit.typing) {
                    Some(Typing::Line(field)) => field.clone().act(None, Some(typed), cx).is_some(),
                    _ => self.insert(row, typed),
                }
            }
            None => false,
        }
    }

    /// Adds typed text to the text area of row `row`, replacing it all after Ctrl+A. Control characters are not text.
    fn insert(&mut self, row: usize, typed: &str) -> bool {
        // A text area takes line breaks (pasted ones as `\n`); no field takes another control character.
        let area = self
            .rows()
            .get(row)
            .is_some_and(|row| row.multiline.is_some());
        let normal;
        let typed = if area && typed.contains('\r') {
            normal = typed.replace("\r\n", "\n").replace('\r', "\n");
            normal.as_str()
        } else {
            typed
        };
        if typed.is_empty()
            || typed
                .chars()
                .any(|c| c.is_control() && !(area && c == '\n'))
        {
            return false;
        }
        self.begin_edit(row);
        let Some(Edit { typing: Typing::Area { text, select_all }, .. }) = self.edit.as_mut() else {
            return false;
        };
        if std::mem::take(select_all) {
            text.clear();
        }
        text.push_str(typed);
        true
    }

    /// The names of the settings the file sets itself (an unreadable or broken file sets none), so a theme the
    /// file leaves out takes the window's own default, as at startup.
    pub fn keys_set(&self) -> Vec<String> {
        let Ok(store) = self.store.as_ref() else {
            return Vec::new();
        };
        let Ok(text) = std::fs::read_to_string(store.path()) else {
            return Vec::new();
        };
        let document = if boltty_state::config::is_json_path(store.path()) {
            serde_json::from_str::<Value>(&text).ok()
        } else {
            boltty_state::config_xml::load_soft(&text)
                .ok()
                .map(|(_, document, _)| document)
        };
        document
            .and_then(|document| {
                document
                    .as_object()
                    .map(|object| object.keys().cloned().collect())
            })
            .unwrap_or_default()
    }

    /// An arrow on a focused slider: its value one step along.
    fn step_slider(&self, id: u32, direction: f64) -> Option<Changes> {
        let rows = self.rows();
        let row = rows.get(id.checked_sub(FIRST_ROW_ID)? as usize)?;
        let RowControl::Slider {
            value,
            min,
            max,
            step,
        } = row.control
        else {
            return None;
        };
        let value = on_step((value + direction * step).clamp(min, max), step);
        Some(row.changes(json!(value)))
    }

    /// Scrolls the body so the row of the control with the keyboard is wholly in view, from the boxes of the last
    /// frame: the control's own box at the body's edge would leave its focus ring under the header or the footer.
    /// A row taller than the body (the colour scheme list) cannot be wholly in view, so then only the control and its
    /// focus ring are brought in: aligning such a row by its top and its bottom by turns hid every other control.
    fn scroll_to_focus(&mut self, kit: &Kit, window: &Window) {
        let (Some((SCREEN, id, control)), Some(body)) =
            (kit.focused_control(window), self.body.get())
        else {
            return;
        };
        if id < FIRST_ROW_ID {
            return;
        }
        // The row holding the control: the one whose box spans the control's vertical centre.
        let centre = f32::from(control.origin.y) + f32::from(control.size.height) / 2.0;
        let shown = self
            .row_boxes
            .borrow()
            .iter()
            .flatten()
            .find(|row| {
                let top = f32::from(row.origin.y);
                (top..=top + f32::from(row.size.height)).contains(&centre)
            })
            .copied()
            .unwrap_or(control);
        let span = if shown.size.height > body.size.height {
            let top = f32::from(control.origin.y) - t::FOCUS_RING_WIDTH;
            (
                top,
                top + f32::from(control.size.height) + 2.0 * t::FOCUS_RING_WIDTH,
            )
        } else {
            let top = f32::from(shown.origin.y);
            (top, top + f32::from(shown.size.height))
        };
        self.scroll_into(span, body, window.scale_factor());
    }

    /// The Settings window over the main window while it is open, and while it fades out after it closed (`look`,
    /// then taking no key and no pointer); None while it is closed. The record's `settings` line and the error
    /// banner's landmark are written either way.
    pub fn render(
        &mut self,
        kit: &Kit,
        colors: &Colors,
        host: &Host,
        look: Option<crate::motion::DialogLook>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let look = look.unwrap_or_default();
        if self.open && self.reveal_editor {
            self.reveal(window);
        }
        // Accounts & models' keyboard: a key field that has just appeared takes it, and after a question opens or a
        // field goes away the panel holds it (so Escape and Enter reach the question).
        if let Some(card) = self.accounts.focus_key.take() {
            self.focus_field(pages::accounts::key_field(card), window, cx);
            // The focus moves after this frame: draw once more, so the field is drawn (and recorded) with it.
            window.refresh();
        } else if std::mem::take(&mut self.accounts.focus_panel) {
            self.edit = None;
            window.focus(&self.focus, cx);
            window.refresh();
        }
        let record = kit.record().clone();
        record.landmark_absent("error-banner", 0);
        record.set_landmark_text("error-banner", 0, String::new());
        for name in [
            "settings-panel",
            "settings-header",
            "settings-nav",
            "settings-nav-heading",
            "settings-title",
            "settings-footer",
            "settings-scrim",
        ] {
            record.landmark_absent(name, 0);
        }
        let drawn = std::mem::take(&mut self.drawn);
        for index in 0..drawn.rows {
            for name in [
                "settings-row",
                "settings-row-title",
                "settings-row-description",
                "settings-row-keys",
            ] {
                record.landmark_absent(name, index);
            }
        }
        // Accounts & models' sign-in dialog and the address it records, until a frame draws them again.
        record.landmark_absent("account-dialog", 0);
        record.landmark_absent("signin-url", 0);
        // The rows' own landmarks (an agent tool's row, AI help's models, key state and test result).
        for (name, index) in std::mem::take(&mut self.marks) {
            record.landmark_absent(name, index);
        }
        for index in 0..drawn.labels {
            record.landmark_absent("settings-group-label", index);
        }
        for index in 0..drawn.dividers {
            record.landmark_absent("settings-divider", index);
        }
        if !self.open && !look.closing {
            return None;
        }
        if !look.closing {
            kit.trap_in_build_order(SCREEN);
        }
        let scale = window.scale_factor();
        self.scroll = self.clamped(self.scroll, scale);
        // A wheel notch glides to the new scroll; anything else (a touchpad, a page change, the keyboard bringing a
        // control into view) moves it at once.
        let notch = std::mem::take(&mut self.wheel_glides);
        let glides = notch && crate::smooth_scroll::list_glides(self.faults, window);
        self.glide.to(self.scroll * scale, glides);
        let drawn = self.glide.frame(
            &record,
            "settings",
            self.faults,
            window,
            serde_json::Map::new(),
        );
        self.drawn_scroll = drawn.round() / scale;
        let mut fields = serde_json::Map::new();
        fields.insert("page".into(), json!(self.page.label()));
        fields.insert(
            "scroll".into(),
            json!({
                "top": (self.drawn_scroll * scale).round() as i64,
                "max": (self.max_scroll() * scale).round() as i64,
            }),
        );
        record.set_screen_fields(SCREEN, fields);
        let hair = t::hairline(scale);
        let viewport = window.viewport_size();
        let place = panel_place(
            f32::from(viewport.width),
            f32::from(viewport.height),
            crate::window_frame::bar_height(window),
            scale,
            self.faults.settings_fixed_size(),
        );
        // The planted fault puts the panel one header lower when the palette opened it.
        let top = if self.from_palette && self.faults.settings_moves() {
            place.top + t::SETTINGS_HEADER_HEIGHT
        } else {
            place.top
        };
        let nav = self.nav(kit, colors, host, hair, window, cx);
        let header = self.header(kit, colors, host, hair, window, cx);
        let body = self.body(kit, colors, host, hair, window, cx);
        let footer = self.footer(kit, colors, host, hair, window, cx);
        let banner = self.banner().map(|text| {
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .h(px(t::SETTINGS_BANNER_HEIGHT))
                .px(px(t::SETTINGS_PADDING_SIDE))
                .border_t(px(hair))
                .border_color(paint(colors.border, 1.0))
                .text_size(px(t::TEXT_UI))
                .text_color(paint(colors.err, 1.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(text.clone())
                .child(record.landmark_with_text("error-banner", 0, text))
        });
        let shadow = t::SHADOW_POPOVER;
        // The page column: the title bar, the rows, the banner while there is a problem, and the footer.
        let page = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(header)
            .child(body)
            .children(banner)
            .child(footer);
        // While it fades out after closing, it takes no key and no pointer.
        let panel = div().size_full().flex().overflow_hidden();
        let panel = if look.closing {
            panel
        } else {
            panel.track_focus(&self.focus).occlude()
        };
        let panel = panel
            .rounded_surface(kit.record(), "settings-panel", t::SETTINGS_PANEL_RADIUS)
            .border(px(hair))
            .border_color(paint(colors.border, 1.0))
            .bg(paint(colors.background, 1.0))
            .shadow(vec![gpui::BoxShadow {
                color: paint(shadow.color(), 1.0).into(),
                offset: point(px(0.0), px(shadow.offset_y)),
                blur_radius: px(shadow.sigma()),
                spread_radius: px(0.0),
                inset: false,
            }])
            .font_family(interface_font())
            .text_color(paint(colors.foreground, 1.0))
            .child(nav)
            .child(page);
        // The dim layer over the whole window: a click on it closes Settings, and nothing under it takes the
        // pointer (the planted fault leaves the click unanswered).
        let close = Rc::clone(host);
        let ignored = self.faults.scrim_click_ignored();
        let scrim = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(paint(
                [0, 0, 0, 255],
                // The planted `scrim-faint` fault dims at a sixth of the strength.
                look.scrim
                    * if self.faults.scrim_faint() {
                        t::SETTINGS_SCRIM_OPACITY / 6.0
                    } else {
                        t::SETTINGS_SCRIM_OPACITY
                    },
            ))
            .child(record.landmark("settings-scrim", 0));
        let scrim = if look.closing {
            scrim
        } else {
            scrim
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    if !ignored {
                        close(Request::Close, window, cx);
                    }
                })
        };
        let ai = self
            .config()
            .map(|config| config.ai.clone())
            .unwrap_or_default();
        // The measuring child is the wrapper's, which has no edge of its own, so it measures the panel's outer box.
        // The panel fades with the backdrop and rises into its place as it opens.
        let placed = div()
            .absolute()
            .left(px(place.left))
            // On whole device pixels, so its text stays sharp while it rises.
            .top(px(top + (look.rise * scale).round() / scale))
            .w(px(place.width))
            .h(px(place.height))
            .opacity(look.panel)
            .child(panel)
            .child(record.landmark("settings-panel", 0))
            // Accounts & models' sign-in dialog, over the panel.
            .children(pages::accounts::dialog(
                &mut self.accounts,
                kit,
                colors,
                host,
                self.faults,
                window,
                cx,
            ))
            // The prompt preview, over the panel too.
            .children(pages::ai_help::preview(
                &mut self.accounts,
                &ai,
                kit,
                colors,
                host,
                window,
                cx,
            ));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(scrim)
                .child(placed)
                .into_any_element(),
        )
    }

    /// The radius of a fill that reaches one of the panel's corners, just inside its border. gpui clips children to
    /// the panel's rectangle, not to its rounded corners, so such a fill rounds the corner itself (the planted fault
    /// leaves it square).
    fn corner_radius(&self, hair: f32) -> f32 {
        if self.faults.settings_corners_square() {
            0.0
        } else {
            // The panel's own corner at the corner step in use, inside its hairline.
            (t::painted_now(t::SETTINGS_PANEL_RADIUS) - hair).max(0.0)
        }
    }

    /// The section list: the heading "Settings" over one item per page, each with its icon, the open page's checked
    /// (the planted fault leaves the last page out).
    fn nav(
        &self,
        kit: &Kit,
        colors: &Colors,
        host: &Host,
        hair: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let record = kit.record();
        let mut list = div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(t::SETTINGS_NAV_WIDTH))
            .h_full()
            .py(px(t::SETTINGS_NAV_PADDING_Y))
            .px(px(t::SETTINGS_NAV_PADDING_X))
            .gap(px(t::SETTINGS_NAV_GAP))
            .border_r(px(hair))
            .border_color(paint(colors.border, 1.0))
            .rounded_l(px(self.corner_radius(hair)))
            .bg(paint(colors.sidebar, 1.0))
            .child(
                div()
                    .relative()
                    .mx(px(t::SETTINGS_NAV_HEADING_INSET))
                    .mb(px(t::SETTINGS_NAV_HEADING_GAP))
                    .text_size(px(t::SETTINGS_NAV_HEADING_SIZE))
                    // Inter's own line span, as the page's text has: the line box starts at the ascender, so the
                    // heading's ink sits where the padding puts it, not lower by gpui's taller default line.
                    .line_height(px(t::SETTINGS_NAV_HEADING_SIZE * t::INTER_LINE_SPAN))
                    .font_weight(FontWeight(f32::from(t::WEIGHT_DIALOG_TITLE)))
                    .child("Settings")
                    .child(record.landmark_with_text("settings-nav-heading", 0, "Settings".into())),
            );
        // A Light window keeps Accounts & models and AI help in the list: AI help says it applies to Full servers.
        let mut shown = Page::shown(self.post_ai && self.light.is_none(), self.faults);
        if self.faults.nav_drops_page() {
            shown.pop();
        }
        for (index, page) in shown.iter().copied().enumerate() {
            let host = Rc::clone(host);
            let item = Control::new(Kind::ListRow, FIRST_PAGE_ID + index as u32, page.label())
                .icon(page.icon())
                .height(t::SETTINGS_NAV_ITEM_HEIGHT)
                .checked(page == self.page)
                .group(PAGES_GROUP)
                .on_click(move |window, cx| host(Request::Page(page), window, cx));
            list = list.child(kit.build(SCREEN, item, window, cx));
        }
        // The measuring child is the wrapper's, which has no edge of its own, so it measures the list's outer box,
        // its right hairline included: the page column starts where the landmark ends.
        div()
            .relative()
            .flex_none()
            .w(px(t::SETTINGS_NAV_WIDTH))
            .h_full()
            .child(list)
            .child(record.landmark("settings-nav", 0))
            .into_any_element()
    }

    /// The footer: that changes apply as they are made, and the button that opens the settings file in an editor
    /// pane (the planted fault leaves it doing nothing).
    fn footer(
        &self,
        kit: &Kit,
        colors: &Colors,
        host: &Host,
        hair: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let host = Rc::clone(host);
        let dead = self.faults.open_settings_file_dead();
        let open = Control::new(Kind::Button, OPEN_FILE_ID, "Open settings file").on_click(
            move |window, cx| {
                if !dead {
                    host(Request::OpenFile, window, cx);
                }
            },
        );
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(t::SPACE_8))
            .h(px(t::SETTINGS_FOOTER_HEIGHT))
            .pl(px(t::SETTINGS_PADDING_SIDE))
            .pr(px(t::SPACE_12))
            .border_t(px(hair))
            .border_color(paint(colors.border, 1.0))
            .text_size(px(t::TEXT_UI))
            .text_color(paint(colors.muted_foreground, 1.0))
            .child(div().flex_1().min_w_0().child(t::SETTINGS_FOOTER_TEXT))
            .child(kit.build(SCREEN, open, window, cx))
            .child(kit.record().landmark_with_text(
                "settings-footer",
                0,
                t::SETTINGS_FOOTER_TEXT.into(),
            ))
            .into_any_element()
    }

    /// The title bar: the open page's name, and Close at its right end (the planted fault leaves Close doing
    /// nothing), over the divider.
    fn header(
        &self,
        kit: &Kit,
        colors: &Colors,
        host: &Host,
        hair: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let reset_host = Rc::clone(host);
        let host = Rc::clone(host);
        let dead = self.faults.close_button_dead();
        let close = Control::new(Kind::IconButton, CLOSE_ID, "Close")
            .icon(Icon::Close)
            .on_click(move |window, cx| {
                if !dead {
                    host(Request::Close, window, cx);
                }
            });
        let title = div()
            .relative()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(t::SETTINGS_TITLE_SIZE))
            .font_weight(FontWeight(f32::from(t::WEIGHT_DIALOG_TITLE)))
            .child(self.page.label())
            .child(
                kit.record()
                    .landmark_with_text("settings-title", 0, self.page.label().into()),
            );
        // Reset page to defaults, while anything on the page differs from its default.
        let reset = self.page_changed().then(|| {
            let host = reset_host;
            let button = Control::new(Kind::ButtonSmall, RESET_PAGE_ID, "Reset page to defaults")
                .group(PAGE_GROUP)
                .tooltip("Put every setting on this page back to Boltty's default")
                .on_click(move |window, cx| host(Request::ResetPage, window, cx));
            kit.build(SCREEN, button, window, cx)
        });
        let face = div()
            .flex()
            .items_center()
            .gap(px(t::SPACE_4))
            .h(px(t::SETTINGS_HEADER_HEIGHT))
            .pl(px(t::SETTINGS_PADDING_SIDE))
            .pr(px(t::SPACE_8))
            .border_b(px(hair))
            .border_color(paint(colors.border, 1.0))
            .rounded_tr(px(self.corner_radius(hair)))
            .bg(paint(colors.background, 1.0))
            .child(title)
            .children(reset)
            .child(kit.build(SCREEN, close, window, cx));
        // Measured from a wrapper with no edge, so the box holds the bottom divider too.
        div()
            .relative()
            .flex_none()
            .child(face)
            .child(kit.record().landmark("settings-header", 0))
            .into_any_element()
    }

    /// The body: the page's rows in one column, a group's label above its first row and a divider between its
    /// rows (none under the planted fault), scrolled by the wheel.
    fn body(
        &mut self,
        kit: &Kit,
        colors: &Colors,
        host: &Host,
        hair: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let rows = self.rows();
        while self.areas.len() < rows.len() {
            self.areas.push(ScrollHandle::new());
        }
        while self.fields.len() < rows.len() {
            self.fields.push(cx.focus_handle());
        }
        self.refresh_lines(&rows);
        *self.row_boxes.borrow_mut() = vec![None; rows.len()];
        let lengths = [Appearance::Dark, Appearance::Light]
            .map(|appearance| self.themes.list(appearance).len());
        for (handles, length) in self.cards.iter_mut().zip(lengths) {
            while handles.len() < length {
                handles.push(cx.focus_handle());
            }
        }
        *self.card_boxes.borrow_mut() = lengths.map(|length| vec![None; length]);
        let mut column = div()
            .relative()
            .top(px(-self.drawn_scroll))
            .flex()
            .flex_col()
            .w_full()
            .px(px(t::SETTINGS_PADDING_SIDE))
            .pt(px(t::SETTINGS_PADDING_TOP))
            .pb(px(t::SETTINGS_PADDING_BOTTOM));
        let mut drawn = Drawn {
            rows: rows.len() as u32,
            ..Drawn::default()
        };
        let dividers = !self.faults.rows_no_dividers();
        let mut marks = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            marks.extend(row.landmarks.iter().map(|(name, mark, _)| (*name, *mark)));
            if let Some(group) = row.group {
                let gap = if index == 0 {
                    0.0
                } else {
                    t::SETTINGS_GROUP_GAP
                };
                column = column.child(
                    div()
                        .relative()
                        .mt(px(gap))
                        .mb(px(t::SETTINGS_GROUP_LABEL_GAP))
                        .line_height(px(t::TEXT_UI * t::INTER_LINE_SPAN))
                        .text_size(px(t::TEXT_UI))
                        .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                        .text_color(paint(colors.muted_foreground, 1.0))
                        .child(group)
                        .child(kit.record().landmark_with_text(
                            "settings-group-label",
                            drawn.labels,
                            group.to_owned(),
                        )),
                );
                drawn.labels += 1;
            } else if index > 0 && dividers && parted(&rows[index - 1], row) {
                column = column.child(
                    div()
                        .relative()
                        .flex_none()
                        .w_full()
                        .h(px(hair))
                        .bg(paint(colors.border, 1.0))
                        .child(kit.record().landmark("settings-divider", drawn.dividers)),
                );
                drawn.dividers += 1;
            }
            let state = self.changed(row);
            column =
                column.child(self.row_element(index, row, state, kit, colors, host, window, cx));
        }
        self.drawn = drawn;
        self.marks = marks;
        let height = Rc::clone(&self.content_height);
        let column = column.child(
            canvas(
                move |bounds, window, _| {
                    // The scroll is held within the page by the last frame's height, so a page whose height changed
                    // is drawn once more: without that, a page that shrank stays scrolled past its end until the
                    // next input, which then moves it from under the pointer.
                    let new = f32::from(bounds.size.height);
                    if (height.replace(new) - new).abs() > 0.5 {
                        window.request_animation_frame();
                    }
                },
                |_, (), _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
        let body_box = Rc::clone(&self.body);
        let wheel = Rc::clone(host);
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .on_scroll_wheel(move |event: &ScrollWheelEvent, window, cx| {
                let delta = crate::smooth_scroll::delta(event);
                let notch = matches!(delta, gpui::ScrollDelta::Lines(_));
                let delta = delta.pixel_delta(px(t::SETTINGS_SCROLL_LINE));
                wheel(Request::Scroll(-f32::from(delta.y), notch), window, cx);
            })
            .child(column)
            .child(
                canvas(
                    move |bounds, _, _| body_box.set(Some(bounds)),
                    |_, (), _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(kit.record().screen_body(SCREEN))
            .into_any_element()
    }

    /// One setting's row: its title and description (which wraps; the planted fault cuts it), and its control at
    /// the right end, or under the words across the row for a list.
    #[allow(clippy::too_many_arguments)]
    fn row_element(
        &self,
        index: usize,
        row: &Row,
        state: Option<(bool, RowDefault)>,
        kit: &Kit,
        colors: &Colors,
        host: &Host,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        if let Some(part) = &row.card {
            return self.card_part(index, row, part, kit, colors, host, window, cx);
        }
        let record = kit.record();
        let place = index as u32;
        let changed = state.as_ref().is_some_and(|(changed, _)| *changed);
        // The row's landmark says what it shows, and whether that is Boltty's default.
        let mut fields = serde_json::Map::new();
        fields.insert("key".into(), json!(row.key));
        fields.insert("value".into(), json!(row.value_text()));
        fields.insert("changed".into(), json!(changed));
        // The table's default for the row's key, also while the row cannot be reset (locked in Post-AI mode).
        fields.insert(
            "default".into(),
            self.default_of(row.key)
                .filter(|_| !row.user_data)
                .map_or(Value::Null, |setting| setting.default.json()),
        );
        // Reset to default on a changed row (on every row with a default under the planted fault), its tooltip
        // naming the default as the row shows it.
        let reset = state
            .as_ref()
            .filter(|(changed, _)| *changed || self.faults.reset_shown_at_default())
            .map(|(_, default)| {
                let host = Rc::clone(host);
                let button = Control::new(
                    Kind::ButtonSmall,
                    FIRST_OPTION_ID + OPTIONS_PER_ROW * place + RESET_PLACE,
                    "Reset to default",
                )
                // A server's own setting keeps its Reset in the group its controls are recorded in.
                .group(Group::horizontal(
                    row.record_group.filter(|group| group.starts_with("instance:")).unwrap_or_else(|| row_group(row.key)),
                ))
                .tooltip(format!("Reset to default: {}", default.1))
                .scrolls()
                .on_click(move |window, cx| host(Request::ResetRow(index), window, cx));
                kit.build(SCREEN, button, window, cx)
            });
        // An agent tool's or a program's Remove, where a changed row has its Reset to default.
        let remove = row.remove.map(|(list, item)| {
            let host = Rc::clone(host);
            let button = Control::new(
                Kind::ButtonSmall,
                FIRST_OPTION_ID + OPTIONS_PER_ROW * place + RESET_PLACE,
                "Remove",
            )
            .group(Group::horizontal(row_group(row.key)))
            // A locked row (Settings > Agents on a Light server) takes no Remove either.
            .enabled(row.enabled)
            .scrolls()
            .on_click(move |window, cx| {
                host(
                    Request::Button(ButtonAction::Remove(list, item)),
                    window,
                    cx,
                );
            });
            kit.build(SCREEN, button, window, cx)
        });
        // The dot before a changed row's title, out in the row's left padding so the words do not move.
        let dot = changed.then(|| {
            div()
                .absolute()
                .left(px(-t::SPACE_12))
                .top(px((t::TEXT_TITLE * t::INTER_LINE_SPAN
                    - t::SETTINGS_CHANGED_DOT)
                    / 2.0))
                .size(px(t::SETTINGS_CHANGED_DOT))
                .rounded(px(t::SETTINGS_CHANGED_DOT / 2.0))
                .bg(paint(colors.ring, 1.0))
        });
        let description = div()
            .relative()
            .mt(px(t::SETTINGS_TITLE_GAP))
            .line_height(px(t::TEXT_DESCRIPTION * t::INTER_LINE_SPAN))
            .text_size(px(t::TEXT_DESCRIPTION))
            .font_weight(FontWeight(f32::from(t::WEIGHT_REGULAR)))
            .text_color(paint(colors.muted_foreground, 1.0))
            .child(row.description.clone())
            .child(record.landmark_with_text(
                "settings-row-description",
                place,
                row.description.to_string(),
            ));
        let description = if self.faults.descriptions_cut() {
            description
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
        } else {
            description
        };
        // A field under its words: the row's landmarks carry the words' box (`text_box`) and the lines the
        // description takes (`description_lines`).
        let under = !row.field_buttons.is_empty();
        let description = if under {
            description.children(row.landmarks.iter().map(|(name, index, _)| {
                record.landmark_lines_field(
                    name,
                    *index,
                    "description_lines",
                    t::TEXT_DESCRIPTION * t::INTER_LINE_SPAN,
                )
            }))
        } else {
            description
        };
        let text_boxes: Vec<AnyElement> = if under {
            row.landmarks
                .iter()
                .map(|(name, index, _)| record.landmark_box_field(name, *index, "text_box"))
                .collect()
        } else {
            Vec::new()
        };
        let words = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .relative()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .line_height(px(t::TEXT_TITLE * t::INTER_LINE_SPAN))
                    .text_size(px(t::TEXT_TITLE))
                    .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                    .text_color(paint(colors.foreground, 1.0))
                    .child(row.label.clone())
                    .child(record.landmark_with_text(
                        "settings-row-title",
                        place,
                        row.label.to_string(),
                    ))
                    .children(card_text(
                        record,
                        row,
                        "server-card-name",
                        &row.label,
                        shaped_width(window, &row.label, t::TEXT_TITLE, t::WEIGHT_MEDIUM),
                    )),
            )
            .child(description)
            .children(dot)
            .children(text_boxes);
        // A list sits under its words, except Omarchy's single card, which sits beside them. A grid of theme
        // cards sits closer to its words and ends lower than other rows.
        let (stacked, grid) = match &row.control {
            RowControl::List { group, items } => {
                let beside = *group == THEME_OMARCHY_GROUP;
                (
                    !beside,
                    !beside && items.iter().any(|item| item.card.is_some()),
                )
            }
            // A text area is as wide as the page and sits under its words.
            _ if row.multiline.is_some()
                && !row
                    .record_group
                    .is_some_and(|group| group.starts_with("provider:")) =>
            {
                (true, false)
            }
            _ => (false, false),
        };
        // A state before the controls: its dot (the theme's ok, agent and err colours; grey is the muted text's)
        // and its words, which say it in text as well as colour.
        let status = row.status.as_ref().map(|(dot, words)| {
            let color = match dot {
                Dot::Grey => colors.muted_foreground,
                Dot::Green => colors.ok,
                Dot::Yellow => colors.agent,
                Dot::Red => colors.err,
            };
            div()
                .relative()
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(t::SPACE_6))
                .child(
                    div()
                        .flex_none()
                        .size(px(t::SPACE_8))
                        .rounded(px(t::SPACE_4))
                        .bg(paint(color, 1.0)),
                )
                .child(
                    div()
                        .relative()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(t::TEXT_DESCRIPTION))
                        .text_color(paint(colors.muted_foreground, 1.0))
                        .child(words.clone())
                        .children(card_text(
                            record,
                            row,
                            "server-card-state",
                            words,
                            shaped_width(window, words, t::TEXT_DESCRIPTION, t::WEIGHT_REGULAR),
                        )),
                )
        });
        // Accounts & models' rows wrap in a narrow window: the words keep a readable width, and the state, the buttons
        // and a field go to the next line rather than past the panel's edge.
        let wraps = row
            .record_group
            .is_some_and(|group| group.starts_with("provider:"));
        let face = div().relative().flex();
        let face = if wraps && !under {
            face.flex_wrap()
        } else {
            face
        };
        // A server card's head (Settings > Servers) keeps its name and state on the first line, the name at least
        // SERVER_NAME_MIN_WIDTH wide, and its buttons on a line of their own under them, as the approved mockup draws
        // it (the planted `server-card-name-hidden` puts them back beside the name, which then shrinks away).
        let server_card = row.record_group.is_some_and(|group| group.starts_with("instance-card:"))
            && !self.faults.is("server-card-name-hidden");
        let face = if server_card { face.flex_wrap() } else { face };
        let words = if wraps {
            words.min_w(px(t::ACCOUNT_WORDS_MIN_WIDTH))
        } else if server_card {
            words.min_w(px(t::SERVER_NAME_MIN_WIDTH))
        } else {
            words
        };
        // A field under its words stretches across the row, as the words do.
        let face = if under {
            face.flex_col()
        } else if stacked {
            face.flex_col().items_start()
        } else {
            face.items_center()
        };
        // The row's own control is built before its chevron, which is drawn after it at the row's right end: Settings
        // walks Tab in build order, so the keyboard reaches them as they are drawn.
        // A server card's chevron ends its first line, before the buttons under it, and Tab reaches it first.
        let control = (!server_card).then(|| self.control(index, row, kit, colors, host, window, cx));
        // The fold chevron at the row's right end, pointing down while open and right while folded.
        let chevron = row.chevron.as_ref().map(|(label, open, action)| {
            let host = Rc::clone(host);
            let action = *action;
            let mut button = Control::new(
                Kind::IconButton,
                FIRST_OPTION_ID + OPTIONS_PER_ROW * place + CHEVRON_PLACE,
                label.clone(),
            )
            .icon(if *open { Icon::ChevronDown } else { Icon::ChevronRight })
            .enabled(row.enabled)
            .scrolls()
            .on_click(move |window, cx| host(Request::Button(action), window, cx));
            // A server card's chevron folds the card; it is not one of the card's buttons, which its group names.
            if let Some(group) = row.record_group.filter(|group| !group.starts_with("instance-card:")) {
                button = button.group(Group::horizontal(group));
            }
            kit.build(SCREEN, button, window, cx)
        });
        let under_line = control
            .is_none()
            .then(|| div().w_full().flex().child(self.control(index, row, kit, colors, host, window, cx)));
        // A provider card's header band, for the record.
        let header_boxes: Vec<AnyElement> = row
            .landmarks
            .iter()
            .filter(|(name, _, _)| *name == "provider-card")
            .map(|(name, index, _)| record.landmark_box_field(name, *index, "header"))
            .collect();
        let (gap, below) = if grid {
            (t::THEME_GRID_GAP, t::THEME_GRID_PADDING_BOTTOM)
        } else {
            (t::SETTINGS_CONTROL_GAP, t::SETTINGS_ROW_PADDING_Y)
        };
        let below = if row.notes.is_empty() { below } else { t::SPACE_8 };
        let face = face.gap(px(gap))
            .w_full()
            .min_h(px(row.min_height.unwrap_or(t::SETTINGS_ROW_MIN_HEIGHT)))
            .pt(px(t::SETTINGS_ROW_PADDING_Y))
            .pb(px(below))
            .child(words)
            .children(status)
            // Reset sits before the control, so the control keeps its place when Reset comes and goes: a second
            // click on a stepper's + after the first must not land on Reset.
            .children(reset)
            .children(remove)
            .children(control)
            .children(chevron)
            .children(under_line)
            .child(record.landmark_with_fields("settings-row", place, fields))
            .children(
                row.landmarks
                    .iter()
                    .filter(|(name, _, _)| !CARD_TEXTS.contains(name))
                    .cloned()
                    .map(|(name, index, fields)| record.landmark_with_fields(name, index, fields)),
            )
            .children(header_boxes)
            .child({
                let boxes = Rc::clone(&self.row_boxes);
                canvas(
                    move |bounds, _, _| {
                        if let Some(slot) = boxes.borrow_mut().get_mut(index) {
                            *slot = Some(bounds);
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full()
            });
        if row.notes.is_empty() {
            return face.into_any_element();
        }
        let boxes = row.notes.iter().enumerate().map(|(at, note)| self.note_box(index, at, note, kit, colors, host, window, cx));
        div()
            .flex()
            .flex_col()
            .w_full()
            .child(face)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .gap(px(t::SPACE_6))
                    .pb(px(t::SETTINGS_ROW_PADDING_Y))
                    .children(boxes.collect::<Vec<_>>()),
            )
            .into_any_element()
    }

    /// Row `index` as part of a card: the head's title with Remove as a cross at its right end, and the label with the
    /// field beside it, or under it where the panel is too narrow for both.
    #[allow(clippy::too_many_arguments)]
    fn card_part(
        &self,
        index: usize,
        row: &Row,
        part: &CardPart,
        kit: &Kit,
        colors: &Colors,
        host: &Host,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let record = kit.record();
        let place = index as u32;
        let mut fields = serde_json::Map::new();
        fields.insert("key".into(), json!(row.key));
        fields.insert("value".into(), json!(row.value_text()));
        fields.insert("changed".into(), json!(false));
        fields.insert("default".into(), Value::Null);
        let title = || record.landmark_with_text("settings-row-title", place, row.label.to_string());
        let head = matches!(part, CardPart::Head(_)).then(|| {
            let remove = row.remove.map(|(list, item)| {
                let host = Rc::clone(host);
                let button = Control::new(
                    Kind::CardButton,
                    FIRST_OPTION_ID + OPTIONS_PER_ROW * place + RESET_PLACE,
                    "Remove",
                )
                .icon(Icon::Close)
                .tooltip(format!("Remove {}", row.label))
                .group(Group::horizontal(row_group(row.key)))
                .enabled(row.enabled)
                .scrolls()
                .on_click(move |window, cx| host(Request::Button(ButtonAction::Remove(list, item)), window, cx));
                kit.build(SCREEN, button, window, cx)
            });
            div()
                .flex()
                .items_center()
                .gap(px(t::SPACE_8))
                .w_full()
                .min_h(px(t::SETTINGS_CARD_HEAD_HEIGHT))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(t::TEXT_TITLE))
                        .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                        .text_color(paint(colors.foreground, 1.0))
                        .child(row.label.clone())
                        .child(title()),
                )
                .children(remove)
        });
        let words: SharedString = match part {
            CardPart::Head(label) => (*label).into(),
            CardPart::Middle | CardPart::Last => row.label.clone(),
        };
        // As high as a field, its words in the middle, so they line up with the field also when a button is under it.
        let label = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .w(px(t::SETTINGS_CARD_LABEL_WIDTH))
            .min_h(px(t::FIELD_HEIGHT))
            .line_height(px(t::TEXT_DESCRIPTION * t::INTER_LINE_SPAN))
            .text_size(px(t::TEXT_DESCRIPTION))
            .text_color(paint(colors.muted_foreground, 1.0))
            .child(div().min_w_0().child(words))
            .children(head.is_none().then(title));
        let control = self.control(index, row, kit, colors, host, window, cx);
        let line = div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap_x(px(t::SPACE_12))
            .w_full()
            .child(label)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w(px(t::SETTINGS_CARD_FIELD_MIN_WIDTH))
                    .min_h(px(t::FIELD_HEIGHT))
                    .items_center()
                    .child(control),
            );
        let (above, below) = match part {
            CardPart::Head(_) => (t::SPACE_4, 0.0),
            CardPart::Middle => (t::SPACE_6, 0.0),
            CardPart::Last => (t::SPACE_6, t::SPACE_12),
        };
        let boxes = Rc::clone(&self.row_boxes);
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_8))
            .w_full()
            .pt(px(above))
            .pb(px(below))
            .children(head)
            .child(line)
            .child(record.landmark_with_fields("settings-row", place, fields))
            .children(
                row.landmarks
                    .iter()
                    .cloned()
                    .map(|(name, index, fields)| record.landmark_with_fields(name, index, fields)),
            )
            .child(
                canvas(
                    move |bounds, _, _| {
                        if let Some(slot) = boxes.borrow_mut().get_mut(index) {
                            *slot = Some(bounds);
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .into_any_element()
    }

    /// One of the boxes under row `index`: its words, and its button at the right end.
    #[allow(clippy::too_many_arguments)]
    fn note_box(
        &self,
        index: usize,
        at: usize,
        note: &Note,
        kit: &Kit,
        colors: &Colors,
        host: &Host,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let host = Rc::clone(host);
        let action = note.action;
        let id = FIRST_ITEM_ID + ITEMS_PER_LIST * index as u32 + at as u32;
        let button = Control::new(Kind::ButtonSmall, id, note.button)
            .group(Group::horizontal("settings-notes"))
            .scrolls()
            .on_click(move |window, cx| host(Request::Button(action), window, cx));
        let scale = window.scale_factor();
        div()
            .relative()
            .flex()
            .items_center()
            .gap(px(t::SPACE_8))
            .w_full()
            .min_h(px(t::SETTINGS_NOTE_HEIGHT))
            .py(px(t::SPACE_2))
            .pl(px(t::SPACE_12))
            .pr(px(t::SPACE_4))
            .border(px(t::hairline(scale)))
            .border_color(paint(colors.border, 1.0))
            .rounded(px(t::radius(t::RADIUS_BUTTON, scale)))
            .bg(paint(colors.card, 1.0))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(t::TEXT_DESCRIPTION))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                            .text_color(paint(colors.foreground, 1.0))
                            .child(note.about.clone()),
                    )
                    .child(div().flex_none().whitespace_nowrap().child(format!("\u{a0}\u{b7} {}", note.says))),
            )
            .child(kit.build(SCREEN, button, window, cx))
            .child(kit.record().landmark_with_text(
                "settings-note",
                at as u32,
                format!("{} \u{b7} {}", note.about, note.says),
            ))
            .into_any_element()
    }

    /// A row's control, built with the kit.
    #[allow(clippy::too_many_arguments)]
    fn control(
        &self,
        index: usize,
        row: &Row,
        kit: &Kit,
        colors: &Colors,
        host: &Host,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let id = FIRST_ROW_ID + index as u32;
        let label = row
            .control_label
            .clone()
            .unwrap_or_else(|| row.label.clone());
        match &row.control {
            RowControl::Switch { on } => {
                let host = Rc::clone(host);
                // The key's value after the click: the opposite of what it holds now, which an inverted switch shows.
                let changes = row.changes(json!(*on == row.inverted));
                let enabled = row.enabled;
                let action = row.action;
                let mut switch = Control::new(Kind::Switch, id, label)
                    .checked(*on)
                    .enabled(enabled)
                    .scrolls();
                if let Some(group) = row.record_group {
                    switch = switch.group(Group::horizontal(group));
                } else if !row.key.is_empty() {
                    switch = switch.group(Group::horizontal(row_group(row.key)));
                }
                let switch = switch.on_click(move |window, cx| {
                    if enabled {
                        match action {
                            Some(action) => host(Request::Button(action), window, cx),
                            None => host(Request::Store(changes.clone()), window, cx),
                        }
                    }
                });
                kit.build(SCREEN, switch, window, cx)
            }
            RowControl::Segments { options, chosen } => {
                // The tray is the kit's segmented switcher's: the muted colour at the switcher's opacity. In the
                // card colour it vanished into the card, and the chosen option (drawn in the background colour)
                // could not be told from the others.
                let mut tray = div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(t::SPACE_2))
                    .h(px(t::SETTINGS_TAB_PILL_HEIGHT))
                    .p(px(t::SPACE_2))
                    .rounded_surface(kit.record(), "settings-pill", t::SETTINGS_PILL_RADIUS)
                    .bg(paint(colors.muted, t::SWITCHER_FILL_OPACITY));
                let group = Group::horizontal(row.record_group.unwrap_or_else(|| row_group(row.key)));
                // A locked row's segments are drawn disabled and take no click (General's "On the same side" while
                // the panels sit apart).
                let enabled = row.enabled;
                for (place, (text, value)) in options.iter().enumerate() {
                    let host = Rc::clone(host);
                    let changes = row.changes(value.clone());
                    let option_id = FIRST_OPTION_ID + OPTIONS_PER_ROW * index as u32 + place as u32;
                    let segment = Control::new(Kind::Segment, option_id, text.clone())
                        .checked(*chosen == Some(place))
                        .enabled(enabled)
                        .group(group)
                        .scrolls()
                        .on_click(move |window, cx| {
                            if enabled {
                                host(Request::Store(changes.clone()), window, cx);
                            }
                        });
                    tray = tray.child(kit.build(SCREEN, segment, window, cx));
                }
                tray.into_any_element()
            }
            RowControl::Field { text, .. } => {
                let focus = self.fields[index].clone();
                let editing = self.edit.as_ref().filter(|edit| edit.row == index);
                let typed = &editing.map_or_else(|| text.clone(), Edit::text);
                // A secret is drawn as dots and recorded as dots (the planted fault records what was typed).
                let dots = "\u{2022}".repeat(typed.chars().count());
                // After Show a secret is drawn and recorded as typed; the planted `key-field-plain` never masks it.
                let masked = row.secret && !row.secret_shown && !self.faults.is("key-field-plain");
                let shown = if masked { dots.as_str() } else { typed };
                let recorded = if masked && !self.faults.key_field_records_text() {
                    dots.as_str()
                } else {
                    typed
                };
                let selected =
                    editing.is_some_and(|edit| matches!(edit.typing, Typing::Area { select_all: true, .. }));
                let typing = focus.is_focused(window);
                let area = row.multiline;
                // A text area's placeholder, none under the planted `prompt-no-placeholder`.
                let placeholder = row
                    .placeholder
                    .as_ref()
                    .filter(|_| !self.faults.prompt_no_placeholder())
                    .map(ToString::to_string)
                    .unwrap_or_default();
                let field_host = Rc::clone(host);
                let width = row.field_width.unwrap_or(t::SETTINGS_FIELD_WIDTH);
                // A disabled row's field (Settings > Sessions with Restore layout off) is drawn disabled and takes
                // no edit.
                let enabled = row.enabled;
                let field = Control::new(
                    if area.is_some() {
                        Kind::TextArea
                    } else {
                        Kind::Field
                    },
                    id,
                    label,
                );
                let field = if row.fill || area.is_some() {
                    field
                } else {
                    field.width(width)
                };
                // A text area starts at four lines and grows a line at a time with its text, to six (then it
                // scrolls); the planted `prompt-box-fixed` keeps it at six.
                let field = if area.is_some() {
                    let lines = if self.faults.prompt_box_fixed() {
                        t::TEXT_AREA_LINES
                    } else {
                        (typed.split('\n').count() as f32)
                            .clamp(t::TEXT_AREA_MIN_LINES, t::TEXT_AREA_LINES)
                    };
                    field
                        .height(lines * t::TEXT_AREA_LINE_HEIGHT + 2.0 * t::SPACE_8)
                        .record_field("placeholder", json!(placeholder))
                } else {
                    field
                };
                let field = field.focus(focus.clone());
                let line = self.lines.get(index).and_then(Option::as_ref).filter(|_| enabled && area.is_none());
                let field = if let Some(line) = line {
                    let look = Look {
                        caret: (t::hairline(window.scale_factor()), t::CARET_HEIGHT),
                        // A hint gives way to typing at once, before the first letter.
                        placeholder: row
                            .placeholder
                            .clone()
                            .filter(|_| !typing)
                            .map(|hint| (hint, colors.muted_foreground)),
                        hidden: masked,
                        record_hidden: Some(masked && !self.faults.key_field_records_text()),
                        ..Look::new("settings", SCREEN, Some(id), colors, kit.record())
                    }
                    .typed_with(Some(focus));
                    let told_host = Rc::clone(host);
                    let tell: Tell =
                        Rc::new(move |told, window, cx| told_host(Request::Typed(index, told), window, cx));
                    line.field.clone().into_control(field, look, tell)
                } else if area.is_some() {
                    let areas = &self.areas[index];
                    field
                        .field_text(recorded)
                        .content(area_text((shown, &placeholder), selected, typing, index, areas, colors))
                } else {
                    let hint = row.placeholder.as_ref().filter(|_| shown.is_empty());
                    field
                        .field_text(recorded)
                        .content(hint.map_or_else(|| still_text(shown, colors), |hint| field_hint(hint, colors)))
                };
                let mut field = field
                    .scrolls()
                    .enabled(enabled)
                    .on_click(move |window, cx| {
                        if enabled {
                            field_host(Request::Edit(index), window, cx);
                        }
                    });
                // A card has no room for the row's description: it is what the field says under the pointer.
                if row.card.is_some() && !row.description.is_empty() {
                    field = field.tooltip(row.description.clone());
                }
                if let Some(group) = row.record_group {
                    field = field.group(Group::horizontal(group));
                } else if !row.key.is_empty() {
                    field = field.group(Group::horizontal(row_group(row.key)));
                }
                // The planted fault `agent-field-out-of-tab-order`: Tab never reaches an agent tool's field.
                if self.faults.agent_field_out_of_tab_order() && row.key.starts_with("agents.") {
                    field = field.inside(false);
                }
                let field = kit.build(SCREEN, field, window, cx);
                // A text area has the count of its characters under it, at the right.
                if let Some(most) = area {
                    return div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .gap(px(t::SPACE_4))
                        .child(field)
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .text_size(px(t::TEXT_DESCRIPTION))
                                .text_color(paint(colors.muted_foreground, 1.0))
                                .child(format!(
                                    "{} of {}",
                                    group_digits(typed.chars().count()),
                                    group_digits(most)
                                )),
                        )
                        .into_any_element();
                }
                // A field under its words: across their full width, never narrower than a model field, with the
                // buttons that act on it at its end on the same line.
                if !row.field_buttons.is_empty() {
                    let buttons = self.button_tray(index, row, &row.field_buttons, kit, host, window, cx);
                    return div()
                        .flex()
                        .items_center()
                        .w_full()
                        .gap(px(t::SPACE_8))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(t::AI_MODEL_FIELD_WIDTH))
                                .child(field),
                        )
                        .child(buttons)
                        .into_any_element();
                }
                // The button that fills an empty field, beside it or under it (the planted `fill-over-text` keeps it
                // by a field that holds text).
                let fill = row.fill_button.as_ref().filter(|_| typed.is_empty() || self.faults.is("fill-over-text"));
                if let Some((text, action)) = fill {
                    let (host, action) = (Rc::clone(host), *action);
                    let button = Control::new(
                        Kind::ButtonSmall,
                        FIRST_OPTION_ID + OPTIONS_PER_ROW * index as u32,
                        text.clone(),
                    )
                    .group(Group::horizontal(row_group(row.key)))
                    .enabled(enabled)
                    .shrinks()
                    .scrolls()
                    .on_click(move |window, cx| host(Request::Button(action), window, cx));
                    // In a card the field takes the room the button leaves, and all of it when the button is under it.
                    let least = row.field_width.unwrap_or(t::SETTINGS_FIELD_WIDTH);
                    return div()
                        .flex()
                        .flex_1()
                        .flex_wrap()
                        .items_center()
                        .gap(px(t::SPACE_8))
                        .child(div().flex_1().min_w(px(least)).child(field))
                        .child(kit.build(SCREEN, button, window, cx))
                        .into_any_element();
                }
                if row.swatch.is_none() && row.reset.is_none() {
                    // A field that fills its row takes what its words leave, but never less than a model field's
                    // width: beside long words it goes to a line of its own instead of shrinking to a sliver.
                    if row.fill {
                        let least = if row.card.is_some() { 0.0 } else { t::AI_MODEL_FIELD_WIDTH };
                        return div()
                            .flex_1()
                            .min_w(px(least))
                            .child(field)
                            .into_any_element();
                    }
                    return field;
                }
                // A colour token: its swatch, its hex field, and Reset while it differs from the theme's.
                let mut parts = div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(t::SPACE_8))
                    .children(
                        row.swatch
                            .map(|colour| swatch(colour, colors, kit.record())),
                    )
                    .child(field);
                if let Some(changes) = row.reset.clone() {
                    let host = Rc::clone(host);
                    let dead = self.faults.color_reset_dead();
                    let mut reset = Control::new(
                        Kind::Button,
                        FIRST_OPTION_ID + OPTIONS_PER_ROW * index as u32,
                        "Reset",
                    )
                    .scrolls()
                    .on_click(move |window, cx| {
                        if !dead {
                            host(Request::Store(changes.clone()), window, cx);
                        }
                    });
                    if let Some(group) = row.record_group {
                        reset = reset.group(Group::horizontal(group));
                    }
                    parts = parts.child(kit.build(SCREEN, reset, window, cx));
                }
                parts.into_any_element()
            }
            RowControl::List { group, items } if items.iter().any(|item| item.card.is_some()) => {
                self.card_grid(index, group, items, kit, host, window, cx)
            }
            RowControl::List { group, items } => {
                let mut list = div().flex().flex_col().w_full().gap(px(t::SPACE_2));
                for (place, item) in items.iter().enumerate() {
                    let host = Rc::clone(host);
                    let item_id = FIRST_ITEM_ID + ITEMS_PER_LIST * index as u32 + place as u32;
                    let mut entry = Control::new(Kind::ListRow, item_id, item.label.clone())
                        .checked(item.checked)
                        .group(Group::vertical(group))
                        .scrolls()
                        .on_click(move |window, cx| {
                            host(Request::Choose(index, place), window, cx);
                        });
                    if let Some(colour) = item.swatch {
                        entry = entry.leading(swatch(colour, colors, kit.record()));
                    }
                    list = list.child(kit.build(SCREEN, entry, window, cx));
                }
                list.into_any_element()
            }
            RowControl::Buttons(buttons) => {
                self.button_tray(index, row, buttons, kit, host, window, cx)
            }
            RowControl::Menu { text } => {
                let host = Rc::clone(host);
                let opener = Control::new(Kind::Button, id, text.clone())
                    .group(Group::horizontal(row_group(row.key)))
                    .enabled(row.enabled)
                    .trailing(
                        gpui::svg()
                            .data(Icon::ChevronDown.svg())
                            .size(px(t::ICON_SIZE_BAR))
                            .text_color(paint(colors.muted_foreground, 1.0)),
                    )
                    .scrolls()
                    .on_click(move |window, cx| host(Request::Menu(index), window, cx));
                kit.build(SCREEN, opener, window, cx)
            }
            RowControl::Stepper {
                value,
                min,
                max,
                step: by,
            } => {
                let group = Group::horizontal(row_group(row.key));
                let unbounded = self.faults.font_stepper_unbounded();
                // One whole step from the value now: 14.67 steps up to 15, down to 14 (in steps of 10, 47 goes to
                // 50 and to 40).
                let step = |up: bool| {
                    let next = if up {
                        ((value / by).floor() + 1.0) * by
                    } else {
                        ((value / by).ceil() - 1.0) * by
                    };
                    if unbounded {
                        next
                    } else {
                        next.clamp(*min, *max)
                    }
                };
                let mut stepper = div().flex().flex_none().items_center().gap(px(t::SPACE_4));
                for (place, (text, up)) in
                    [("\u{2212}", false), ("+", true)].into_iter().enumerate()
                {
                    let host = Rc::clone(host);
                    let changes = row.changes(json!(step(up)));
                    let button = Control::new(
                        Kind::Button,
                        FIRST_OPTION_ID + OPTIONS_PER_ROW * index as u32 + place as u32,
                        text,
                    )
                    .group(group)
                    // The record writes the size shown between the two buttons as each one's `value` (with the
                    // range as `min` and `max`); a button draws none of it.
                    .slider(f64::from(*value), f64::from(*min), f64::from(*max))
                    .scrolls()
                    .on_click(move |window, cx| host(Request::Store(changes.clone()), window, cx));
                    let button = kit.build(SCREEN, button, window, cx);
                    stepper = if up {
                        stepper.child(button)
                    } else {
                        stepper.child(button).child(
                            div()
                                .min_w(px(t::SETTINGS_STEPPER_VALUE_WIDTH))
                                .flex()
                                .justify_center()
                                .font_family(t::TERMINAL_FONT_FAMILY)
                                .text_size(px(t::TEXT_UI))
                                .child(number_text(*value)),
                        )
                    };
                }
                stepper.into_any_element()
            }
            RowControl::Slider {
                value, min, max, ..
            } => {
                let host = Rc::clone(host);
                let slider = Control::new(Kind::Slider, id, label)
                    .slider(*value, *min, *max)
                    .scrolls()
                    .on_click(move |window, cx| host(Request::Slide(index), window, cx));
                kit.build(SCREEN, slider, window, cx)
            }
            RowControl::Says(says) => div()
                .flex_none()
                .max_w(px(t::AI_MODEL_FIELD_WIDTH))
                .text_size(px(t::TEXT_DESCRIPTION))
                .text_color(paint(colors.muted_foreground, 1.0))
                .child(says.clone())
                .into_any_element(),
            // The keys as drawn, under the row's index, for the record.
            RowControl::Keys(keys) => div()
                .relative()
                .flex_none()
                .font_family(t::TERMINAL_FONT_FAMILY)
                .text_size(px(t::TEXT_UI))
                .text_color(paint(colors.muted_foreground, 1.0))
                .child(keys.clone())
                .child(kit.record().landmark_with_text("settings-row-keys", index as u32, keys.to_string()))
                .into_any_element(),
        }
    }

    /// Row `index`'s buttons side by side: a row of buttons, or the buttons at the end of a field.
    #[allow(clippy::too_many_arguments)]
    fn button_tray(
        &self,
        index: usize,
        row: &Row,
        buttons: &[(SharedString, ButtonAction)],
        kit: &Kit,
        host: &Host,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let mut tray = div().flex().flex_none().items_center().gap(px(t::SPACE_8));
        // Accounts & models' buttons wrap within the panel's width in a narrow window.
        if row.record_group.is_some_and(|group| group.starts_with("provider:")) {
            tray = tray.flex_wrap().max_w_full();
        }
        for (place, (text, action)) in buttons.iter().enumerate() {
            let host = Rc::clone(host);
            let action = *action;
            let button_id = FIRST_OPTION_ID + OPTIONS_PER_ROW * index as u32 + place as u32;
            let enabled = row.enabled;
            // Accounts & models' and Settings > Servers' buttons are the small ones of their cards (24 high); a server
            // card's menu is a card button, an icon button of that height. The planted fault
            // `servers-control-wrong-height` draws the server cards' buttons at the default height.
            let server = match action {
                ButtonAction::Server(server) => Some(server),
                _ => None,
            };
            let kind = match server {
                Some(server) if server.act == pages::servers::ServerAct::More
                    && self.faults.is("servers-control-wrong-height") =>
                {
                    Kind::IconButton
                }
                Some(server) if server.act == pages::servers::ServerAct::More => Kind::CardButton,
                Some(_) if self.faults.is("servers-control-wrong-height") => Kind::Button,
                Some(_) => Kind::ButtonSmall,
                None if matches!(action, ButtonAction::Account(_)) => Kind::ButtonSmall,
                None => Kind::Button,
            };
            let mut button = Control::new(kind, button_id, text.clone())
                .scrolls()
                .enabled(enabled)
                .on_click(move |window, cx| {
                    if enabled {
                        host(Request::Button(action), window, cx);
                    }
                });
            let primary = match action {
                ButtonAction::Apply => true,
                ButtonAction::Account(account) => account.primary(),
                ButtonAction::Server(server) => server.primary,
                _ => false,
            };
            if server.is_some_and(|server| server.act == pages::servers::ServerAct::More) {
                button = button.icon(Icon::More);
            }
            if primary {
                button = button.primary();
            }
            // Accounts & models' buttons give way in a narrow window rather than leave the panel.
            if matches!(action, ButtonAction::Account(_)) {
                button = button.shrinks();
            }
            if let Some(group) = row.record_group {
                button = button.group(Group::horizontal(group));
            }
            tray = tray.child(kit.build(SCREEN, button, window, cx));
        }
        tray.into_any_element()
    }

    /// A list of theme cards, as many beside each other as the panel holds. The dark and the light set are each one
    /// Tab stop: the card with the keyboard, else the chosen theme's. Omarchy's single card sits beside its row's
    /// words, its own room reaching into the row's.
    #[allow(clippy::too_many_arguments)]
    fn card_grid(
        &self,
        index: usize,
        group: &'static str,
        items: &[ListItem],
        kit: &Kit,
        host: &Host,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let set = match group {
            THEME_DARK_GROUP => Some(card_set(Appearance::Dark)),
            THEME_LIGHT_GROUP => Some(card_set(Appearance::Light)),
            _ => None,
        };
        let handles: &[FocusHandle] = set.map_or(&[], |set| self.cards[set].as_slice());
        let stop = handles
            .iter()
            .take(items.len())
            .position(|handle| handle.is_focused(window))
            .or_else(|| items.iter().position(|item| item.checked))
            .unwrap_or(0);
        let every = self.faults.is("theme-every-card-stops");
        let width = if self.faults.is("theme-cards-wide") {
            t::THEME_CARD_WIDTH + t::SPACE_12
        } else {
            t::THEME_CARD_WIDTH
        };
        let mut cards = Vec::with_capacity(items.len());
        for (place, item) in items.iter().enumerate() {
            let Some(face) = item.card.clone() else {
                continue;
            };
            let id = FIRST_ITEM_ID + ITEMS_PER_LIST * index as u32 + place as u32;
            let choose = Rc::clone(host);
            let mut card = Control::new(Kind::ThemeCard, id, item.label.clone())
                .tooltip(item.label.clone())
                .checked(face.mark == Mark::Chosen)
                .group(Group::horizontal(group))
                .scrolls()
                .card(face)
                .width(width)
                .on_click(move |window, cx| choose(Request::Choose(index, place), window, cx));
            if let Some(handle) = handles.get(place) {
                card = card.focus(handle.clone()).tab_stop(place == stop || every);
            }
            let card = kit.build(SCREEN, card, window, cx);
            let Some(set) = set else {
                cards.push(card);
                continue;
            };
            let boxes = Rc::clone(&self.card_boxes);
            let mut kept = div()
                .relative()
                .flex_none()
                .child(card)
                .child(
                    canvas(
                        move |bounds, _, _| {
                            if let Some(slot) = boxes.borrow_mut()[set].get_mut(place) {
                                *slot = Some(bounds);
                            }
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .id(("theme-card-place", id as usize));
            // The planted fault chooses a theme as soon as the pointer is over its card.
            if self.faults.is("theme-hover-previews") && !item.checked {
                let hovered = Rc::clone(host);
                kept = kept.on_hover(move |inside, window, cx| {
                    if *inside {
                        hovered(Request::Choose(index, place), window, cx);
                    }
                });
            }
            cards.push(kept.into_any_element());
        }

        if group == THEME_OMARCHY_GROUP {
            // The card's room reaches into the row's own, so the miniature lines up with the controls above and below.
            return div()
                .flex_none()
                .mt(px(-t::THEME_CARD_PADDING))
                .mr(px(-t::THEME_CARD_PADDING))
                .mb(px(-t::THEME_CARD_PADDING))
                .children(cards)
                .into_any_element();
        }
        let columns = self.card_columns(window);
        let mut grid = div()
            .flex()
            .flex_col()
            .items_start()
            .ml(px(-t::THEME_CARD_PADDING));
        let mut cards = cards.into_iter().peekable();
        while cards.peek().is_some() {
            grid = grid.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(t::THEME_CARD_GAP))
                    .children(cards.by_ref().take(columns)),
            );
        }
        grid.into_any_element()
    }
}

/// A colour shown as a small square with the border colour round it: a token's value, a scheme's background.
fn swatch(colour: [u8; 4], colors: &Colors, record: &ControlRecord) -> AnyElement {
    let radius = t::radius_in(t::RADIUS_SMALL, t::scale_now(), t::SETTINGS_SWATCH);
    // The surface line measures the borderless wrapper: the swatch's outer box, border included.
    div()
        .flex_none()
        .relative()
        .size(px(t::SETTINGS_SWATCH))
        .child(record.surface("swatch", radius))
        .child(
            div()
                .size_full()
                .rounded(px(t::painted(radius, t::RADIUS_SMALL)))
                .border_1()
                .border_color(paint(colors.border, 1.0))
                .bg(paint(colour, 1.0)),
        )
        .into_any_element()
}

/// The inside of a field that takes no edit now.
fn still_text(shown: &str, colors: &Colors) -> AnyElement {
    div()
        .flex()
        .items_center()
        .w_full()
        .text_size(px(t::TEXT_UI))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_color(paint(colors.foreground, 1.0))
                .child(shown.to_owned()),
        )
        .into_any_element()
}

/// An empty field's inside: what may go there, in the muted colour.
fn field_hint(hint: &SharedString, colors: &Colors) -> AnyElement {
    div()
        .w_full()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(px(t::TEXT_UI))
        .text_color(paint(colors.muted_foreground, 1.0))
        .child(hint.clone())
        .into_any_element()
}

/// A text area's inside: its text wrapped, all of it on the selection colour after Ctrl+A, scrolling inside the
/// box; while it is typed in the text stays scrolled to its end and a bar closes it. While it is empty it shows its
/// placeholder in the muted colour, after the bar.
fn area_text(
    (shown, placeholder): (&str, &str),
    selected: bool,
    typing: bool,
    index: usize,
    scroll: &ScrollHandle,
    colors: &Colors,
) -> AnyElement {
    let text = if typing {
        format!("{shown}\u{258F}")
    } else {
        shown.to_owned()
    };
    let mut words = div().w_full().text_color(paint(colors.foreground, 1.0));
    if shown.is_empty() && !placeholder.is_empty() {
        words = words
            .flex()
            .children(typing.then_some(text))
            .child(
                div()
                    .min_w_0()
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(placeholder.to_owned()),
            );
    } else {
        words = words.child(text);
    }
    if selected {
        words = words.bg(paint(colors.accent, 1.0));
    }
    if typing {
        scroll.scroll_to_bottom();
    }
    div()
        .id(("settings-text-area", index))
        .w_full()
        .h_full()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .text_size(px(t::TEXT_UI))
        .line_height(px(t::TEXT_AREA_LINE_HEIGHT))
        .child(words)
        .into_any_element()
}

/// A count with a comma between thousands (`4,000`).
pub(crate) fn group_digits(count: usize) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The landmarks a Settings > Servers card draws over its name's and its state's own text rather than over the row.
const CARD_TEXTS: [&str; 2] = ["server-card-name", "server-card-state"];

/// A server card's `name` landmark (one of [`CARD_TEXTS`], when the row carries it) over the element it is drawn in:
/// its whole `text` and `text_width`, the text's shaped width before any ellipsis, so a check can tell a cut one.
fn card_text(record: &ControlRecord, row: &Row, name: &str, text: &str, text_width: f32) -> Option<AnyElement> {
    let (name, index, mut fields) = row.landmarks.iter().find(|(mark, _, _)| *mark == name).cloned()?;
    fields.insert("text_width".into(), json!(text_width));
    record.set_landmark_text(name, index, text.to_owned());
    Some(record.landmark_with_fields(name, index, fields))
}

/// The width of `text` in logical pixels, in the interface font at `size` and `weight`.
pub(crate) fn shaped_width(window: &Window, text: &str, size: f32, weight: u16) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let mut font = gpui::font(interface_font());
    font.weight = FontWeight(f32::from(weight));
    let runs = [gpui::TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
        letter_spacing: None,
    }];
    f32::from(window.text_system().shape_line(SharedString::from(text.to_owned()), px(size), &runs).width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_read_with_commas() {
        assert_eq!(
            (
                group_digits(0),
                group_digits(999),
                group_digits(4000),
                group_digits(1_234_567)
            ),
            ("0".into(), "999".into(), "4,000".into(), "1,234,567".into())
        );
    }

    #[test]
    fn typed_numbers_become_the_values_the_config_stores() {
        assert_eq!(whole_number(" 45 "), Ok(json!(45)));
        assert!(whole_number("4.5").is_err());
        assert!(whole_number("-1").is_err());
        assert_eq!(number("15"), Ok(json!(15)));
        assert_eq!(number("1.1"), Ok(json!(1.1)));
        assert!(number("wide").is_err());
        assert_eq!(text("en_GB"), Ok(json!("en_GB")));
    }

    #[test]
    fn numbers_show_as_short_as_they_read() {
        assert_eq!(number_text(14.67), "14.67");
        assert_eq!(number_text(1.0), "1");
        assert_eq!(number_text(1.25), "1.25");
    }

    #[test]
    fn a_slider_value_lands_on_its_step() {
        // 0.5 + 0.5975 x 0.5 = 0.79874, the gate's click at scale 1, is 0.8 on the 0.01 step.
        assert_eq!(on_step(0.798_742, 0.01), 0.8);
        assert_eq!(on_step(0.8 + 0.01, 0.01), 0.81);
    }

    #[test]
    fn a_segmented_row_checks_the_option_that_stores_the_value_now() {
        let options = [("Top", json!("horizontal")), ("Side", json!("vertical"))];
        let row = Row::segments("tab_style", "Tabs", "", &options, &json!("vertical"));
        let RowControl::Segments { chosen, .. } = row.control else {
            panic!("a segmented row");
        };
        assert_eq!(chosen, Some(1));
        assert_eq!(row_group("tab_style"), "row:tab_style");
        assert_eq!(
            row.changes(json!("horizontal")),
            vec![("tab_style", Some(json!("horizontal")))]
        );
    }
}
