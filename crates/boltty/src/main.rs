//! Boltty's window, drawn with gpui-ce, as a client of the session server.
//!
//! ```text
//!   boltty [--config FILE] [--socket PATH | --instance NAME] [--post-ai] [--size WxH] [--exec "CMD"]
//!   boltty --connect HOST [--instance NAME] [--session NAME] [--config FILE] [--size WxH]
//!   boltty --version
//! ```
//!
//! The commands are `boltty-cli`'s. When no session server runs, the window starts `boltty-server`, the program
//! beside its own. --size is the window's size in logical pixels; --exec runs CMD with bash -c instead of the
//! user's shell, and the pane stays open after it ends. --connect opens a window for the session server on HOST,
//! reached over the system's ssh (connect_view.rs); --instance names the server instance the window is for, here or
//! on that host (`main` without it);
//! --session shows the session of that name first.

// Pixel arithmetic converts between float positions and cell counts all through this crate. The values are
// bounded (window sides at most 16384 px, grids at most 1000 x 1000 cells), so no cast here can wrap or lose
// a whole pixel.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap
)]

mod agent_link;
mod blocks_view;
mod cards_view;
mod cells;
mod clipboard_bridge;
mod clipboard_text;
mod connect_view;
// Item by item, the window chrome uses the rest of the control set and the icons.
#[allow(dead_code)]
mod control_look;
mod control_record;
#[allow(dead_code)]
mod controls;
mod editor_pane;
mod font_fallback;
mod fonts;
mod frame_trace;
mod glyphs;
mod grid_element;
#[allow(dead_code)]
mod icons;
mod images;
mod keys;
mod lane;
mod link;
mod main_window;
// The switch uses part of the motion kit; menus, dialogs, folds, the caret and scrolling use the rest.
#[allow(dead_code)]
mod motion;
mod palette;
mod pane;
// The floating screens use the rest of the popover; until each is in, the test popover uses some of it.
#[allow(dead_code)]
mod popover;
mod recent;
mod request_log;
mod server_lane;
mod settings;
mod smooth_scroll;
mod spelling;
mod text_field;
mod theme_card;
// The controls and the window chrome use the rest of the table.
mod omarchy_follow;
#[allow(dead_code)]
mod tokens;
mod tree_lines;
mod whole_text;
mod window_frame;
mod window_theme;

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
};

use boltty_api::Client;
use boltty_client::window_tools::RunExtras;
use boltty_state::config::{Config, StartupOverrides};
use boltty_state::cursor_blink::Blink;
use gpui::{
    App, AppContext, Bounds, SharedString, TextRenderingMode, TitlebarOptions, WindowBounds,
    WindowOptions, point, px, size,
};
use serde_json::{Value, json};

use crate::{
    control_record::ControlRecord,
    controls::Kit,
    grid_element::{PANE_PADDING, TextSettings},
    main_window::{LiveSettings, MainWindow, WindowSetup, shared_trace},
    palette::Palette,
};

/// The window's title.
pub(crate) const TITLE: &str = "Boltty";
const USAGE: &str =
    "usage: boltty [--config FILE] [--socket PATH | --instance NAME] [--post-ai] [--size WxH] [--exec \"CMD\"]
       boltty --connect HOST [--instance NAME] [--session NAME] [--config FILE] [--size WxH]
       boltty --version
Commands are in boltty-cli (boltty-cli --help).";
/// The window's application id: xdg_toplevel app_id on Wayland, WM_CLASS on X11. It matches the desktop file's
/// StartupWMClass and the icon name, so a panel or taskbar finds the entry and the icon for the window.
const APP_ID: &str = "boltty";
const DEFAULT_SIZE: (f32, f32) = (1240.0, 760.0);

struct Arguments {
    socket: Option<PathBuf>,
    config: Option<PathBuf>,
    size: (f32, f32),
    exec: Option<String>,
    overrides: StartupOverrides,
    /// The host whose session server the window is for (--connect), checked as ssh will be handed it.
    connect: Option<String>,
    /// The session the window shows first (--session), by its exact name.
    session: Option<String>,
    /// The server instance the window is for (--instance), on this computer or on the --connect host.
    instance: Option<String>,
    /// The window group the window takes (--window, not in the usage: a moved tab's new window, a reopened one).
    window: Option<String>,
    /// The group is a closed window brought back (--reopened, with --window): the window's banner says so.
    reopened: bool,
}

fn parse_size(text: &str) -> Result<(f32, f32), String> {
    let (w, h) = text
        .split_once('x')
        .ok_or_else(|| format!("--size {text}: expected WIDTHxHEIGHT, such as 1240x760"))?;
    let number = |part: &str| {
        part.parse::<u32>()
            .ok()
            .filter(|n| (200..=16384).contains(n))
            .ok_or_else(|| {
                format!("--size {text}: each side must be a whole number from 200 to 16384")
            })
    };
    Ok((number(w)? as f32, number(h)? as f32))
}

/// Why the command line is refused.
enum Refused {
    /// An argument the window does not take: a command, most often, which is `boltty-cli`'s.
    Unknown(String),
    /// An argument whose value is missing or wrong.
    Value(String),
}

fn parse_arguments() -> Result<Arguments, Refused> {
    let mut args = Arguments {
        socket: None,
        config: None,
        size: DEFAULT_SIZE,
        exec: None,
        overrides: StartupOverrides::default(),
        connect: None,
        session: None,
        instance: None,
        window: None,
        reopened: false,
    };
    let mut items = std::env::args().skip(1);
    while let Some(item) = items.next() {
        let mut value = |name: &str| {
            items
                .next()
                .ok_or_else(|| Refused::Value(format!("{name} needs a value")))
        };
        match item.as_str() {
            "--socket" => args.socket = Some(PathBuf::from(value("--socket")?)),
            "--config" => args.config = Some(PathBuf::from(value("--config")?)),
            "--size" => args.size = parse_size(&value("--size")?).map_err(Refused::Value)?,
            "--exec" => args.exec = Some(value("--exec")?),
            "--window" => args.window = Some(value("--window")?),
            "--reopened" => args.reopened = true,
            "--instance" => {
                let name = value("--instance")?;
                boltty_client::instance::check_name(&name).map_err(|error| Refused::Value(error.to_string()))?;
                args.instance = Some(name);
            }
            "--connect" => {
                let host = value("--connect")?;
                if let Some(problem) = boltty_client::remote::host_problem(&host)
                    && !control_record::Faults::from_environment().is("picker-passes-option")
                {
                    return Err(Refused::Value(format!("--connect: {problem}")));
                }
                args.connect = Some(host);
            }
            "--session" => {
                let name = value("--session")?;
                if name.is_empty() || name.starts_with('-') || name.chars().any(char::is_control) {
                    return Err(Refused::Value(
                        "--session: a session name cannot be empty, start with \u{201c}-\u{201d} or hold control characters".into(),
                    ));
                }
                args.session = Some(name);
            }
            "--version" | "-V" => {
                println!("boltty {}", boltty_client::BUILD_VERSION);
                std::process::exit(0);
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            flag if args.overrides.parse_flag(flag) => {}
            _ => return Err(Refused::Unknown(item)),
        }
    }
    Ok(args)
}

/// The pane's tab: with --exec a new tab running `bash -c CMD`; otherwise the server's first tab when it already
/// has one (as today's window shows the session it joins), or a new tab running the server's default shell. The
/// flag says the window opened that shell tab itself (a fresh session, no --exec): such a window is a new window,
/// which `new_window_panes` may split.
/// Whether the session server takes what a window may send with `run` besides the command (the appearance and the
/// first-start logo): its hello says `logo_first`. An older server refuses arguments it does not know.
fn server_takes_extras(client: &Client) -> bool {
    client
        .exchange(3, "hello", &json!({}))
        .is_ok_and(|hello| hello["logo_first"] == true)
}

/// The id this window gives itself as a client of the session server: unique on this machine while it runs (the
/// process id and the start time), printable ASCII.
fn window_client_id() -> String {
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("window-{}-{started:x}", std::process::id())
}

/// The file in Boltty's state folder that records that the first-start logo was shown, so it shows once.
const LOGO_MARKER: &str = "first-start-logo";

/// Whether the first tab opened by this window draws Boltty's logo before its shell: only the first time Boltty runs
/// (no marker yet), with the "Logo at first start" setting on, on a server that takes it, and where the state folder
/// can hold the marker, which is written now. The planted faults `logo-every-start`, `logo-setting-ignored` and
/// `logo-first-sent-to-old-server` each drop one of these conditions.
fn first_start_logo(config: &Config, takes: bool, faults: control_record::Faults) -> bool {
    if !config.first_start_logo && !faults.is("logo-setting-ignored") {
        return false;
    }
    if !takes && !faults.is("logo-first-sent-to-old-server") {
        return false;
    }
    let Some(folder) = boltty_state::platform::state_folder() else {
        return false;
    };
    let marker = folder.join(LOGO_MARKER);
    if marker.exists() && !faults.is("logo-every-start") {
        return false;
    }
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(&marker, b"shown\n"))
        .is_ok()
}

fn open_tab(
    client: &Client,
    exec: Option<&str>,
    rows: usize,
    cols: usize,
    extras: RunExtras,
    logo: impl FnOnce() -> bool,
) -> Result<(String, bool), String> {
    let Some(command) = exec else {
        let existing = client
            .tab_ids()
            .map_err(|e| format!("listing the session's tabs: {}", e.message))?;
        return match existing.into_iter().next() {
            Some(tab) => Ok((tab, false)),
            None => {
                // Only a tab opened here can show the first-start logo; one the session already has never does.
                let extras = RunExtras {
                    logo_first: logo(),
                    ..extras
                };
                boltty_client::window_tools::new_terminal_extra(
                    client, None, None, false, rows, cols, extras,
                )
                .map(|tab| (tab, true))
            }
        };
    };
    let defaults = client
        .exchange(3, "shell_defaults", &json!({}))
        .map_err(|e| format!("asking for the shell defaults: {}", e.message))?;
    let home = defaults
        .get("home")
        .and_then(Value::as_str)
        .ok_or("the server reported no home directory")?
        .to_owned();
    let tab = client
        .request(
            "open_tab",
            &json!({"rows": rows, "cols": cols, "allow_agent": false}),
            true,
        )
        .map_err(|e| format!("opening the pane: {}", e.message))?;
    let id = tab["tab_id"]
        .as_str()
        .ok_or("the server sent no tab id")?
        .to_owned();
    client
        .request(
            "run",
            &json!({"tab_id": id, "argv": ["bash", "-c", command], "cwd": home}),
            true,
        )
        .map_err(|e| format!("running --exec: {}", e.message))?;
    // The window shows the session's active tab: the command's own tab is the one asked for.
    let mut workspace = client
        .workspace_get()
        .map_err(|e| format!("reading the workspace: {}", e.message))?;
    if let Some(index) = workspace
        .groups
        .iter()
        .position(|group| group.layout.leaves().contains(&id))
    {
        workspace.active = index;
        client
            .workspace_set(&workspace)
            .map_err(|e| format!("showing the --exec tab: {}", e.message))?;
    }
    Ok((id, false))
}

/// The settings the settings file sets itself, by name, so a value it leaves out takes the window's own default
/// rather than the old window's. An unreadable or broken file sets nothing: `Config::load` has already reported it
/// and used the defaults. A bad value of a setting that falls back on its own (`tab_groups`, `new_window_panes`)
/// leaves the others set, as `Config::load` does.
/// Whether the settings file reads as settings: true when there is none, false when it is there but does not parse
/// (the first-start card then never asks, since its answer would overwrite the file).
fn settings_file_reads(explicit: Option<&Path>) -> bool {
    let Some(path) = explicit
        .map(Path::to_owned)
        .or_else(boltty_state::platform::settings_path)
    else {
        return true;
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => Config::from_file(&path, &text).is_ok(),
        Err(_) => true,
    }
}

fn settings_names(explicit: Option<&Path>) -> Vec<String> {
    let Some(path) = explicit
        .map(Path::to_owned)
        .or_else(boltty_state::platform::settings_path)
    else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let document = if boltty_state::config::is_json_path(&path) {
        serde_json::from_str::<serde_json::Value>(&text).ok()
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

/// The sentence naming the keys in the settings file that Boltty ignores.
fn unknown_keys_notice(explicit: Option<&Path>) -> Option<String> {
    let path = explicit
        .map(Path::to_owned)
        .or_else(boltty_state::platform::settings_path)?;
    let text = std::fs::read_to_string(&path).ok()?;
    boltty_state::unknown_keys::file_notice(&path, &text)
}

/// The sentence naming the settings file's problem, when it has one.
fn settings_problem(explicit: Option<&Path>) -> Option<String> {
    let path = explicit
        .map(Path::to_owned)
        .or_else(boltty_state::platform::settings_path)?;
    boltty_state::settings::Settings::open(path).ok()?.problem_notice()
}

/// The config as this window uses it: the file's settings where it sets them, else this window's own defaults
/// where they differ from the old window's. The terminal's text follows the design rulebook (`JetBrains Mono` 16,
/// line height 1.2) and the interface font is Inter, bundled with the window (the old window's Geist is not).
/// The window draws with it, and Settings shows it, so a setting the file leaves out shows the value in use. The
/// old window keeps `Config`'s own defaults.
fn with_window_defaults(config: &Config, is_set: &dyn Fn(&str) -> bool) -> Config {
    let mut config = config.clone();
    if !is_set("font_family") {
        config.font_family = tokens::TERMINAL_FONT_FAMILY.to_owned();
    }
    if !is_set("font_size") && !is_set("font_size_pt") {
        config.font_size = tokens::TERMINAL_FONT_SIZE;
        config.font_size_pt = tokens::TERMINAL_FONT_SIZE * 3.0 / 4.0;
    }
    if !is_set("cell_height_scale") || config.cell_height_scale <= 0.0 {
        config.cell_height_scale = tokens::TERMINAL_LINE_HEIGHT;
    }
    if config.cell_width_scale <= 0.0 {
        config.cell_width_scale = 1.0;
    }
    if !is_set("ui_font_family") || config.ui_font_family.trim().is_empty() {
        config.ui_font_family = controls::DEFAULT_INTERFACE_FONT.to_owned();
    }
    // Graphite is the new window's theme where the file names none.
    if !is_set("theme_dark") {
        config.theme_dark =
            boltty_state::themes::default_id(boltty_state::themes::Appearance::Dark).to_owned();
    }
    if !is_set("theme_light") {
        config.theme_light =
            boltty_state::themes::default_id(boltty_state::themes::Appearance::Light).to_owned();
    }
    config
}

/// The terminal's text, from the config with this window's defaults ([`with_window_defaults`]).
/// The family is the one the file names, or empty for "the system's monospace", which [`usable_text`] resolves.
fn text_settings(config: &Config, is_set: &dyn Fn(&str) -> bool) -> TextSettings {
    let named = is_set("font_family");
    let config = with_window_defaults(config, is_set);
    TextSettings {
        family: if named {
            config.font_family.into()
        } else {
            SharedString::default()
        },
        fallbacks: Arc::default(),
        glyph_fallback: true,
        ligatures: config.font_ligatures,
        size: config.font_size,
        line_height: config.cell_height_scale,
        width_scale: config.cell_width_scale,
    }
}

/// The terminal's text with a family that is there to draw it, and the faces for what it lacks.
///
/// With no `font_family` the family is fontconfig's monospace when that is an installed monospace face, else the
/// bundled JetBrains Mono, and nothing is said. A `font_family` that names no installed (or bundled) family would
/// fall back to whatever face the system picks, often a proportional one, and then the grid's cells and the command
/// input's spaces take that face's widths: it is replaced by the bundled terminal font, and the message says so and
/// how to fix it. The fallback faces are the system monospace and the symbol faces of
/// [`font_fallback::FIXED_FALLBACKS`] that are installed. `installed` is the text system's family names.
pub(crate) fn usable_text(
    mut text: TextSettings,
    installed: &[String],
) -> (TextSettings, Option<String>) {
    let faults = control_record::Faults::from_environment();
    let have = |name: &str| {
        installed
            .iter()
            .any(|known| known.eq_ignore_ascii_case(name))
    };
    // The system's monospace is neither the default nor a fallback (Marc, 2026-11-28): a Nerd Font build of a
    // family can draw digits and letters differently from the font it is named after. The planted
    // `default-uses-fontconfig` brings back the old default, fontconfig's monospace.
    let system = faults
        .default_uses_fontconfig()
        .then(font_fallback::system_monospace)
        .flatten()
        .filter(|family| have(family));
    let mut message = None;
    if text.family.is_empty() {
        text.family = system
            .clone()
            .unwrap_or_else(|| tokens::TERMINAL_FONT_FAMILY.to_owned())
            .into();
    } else if !have(&text.family) && !faults.missing_font_kept() {
        let asked = std::mem::replace(&mut text.family, tokens::TERMINAL_FONT_FAMILY.into());
        message = Some(format!(
            "font_family \"{asked}\" is not installed, so the terminal uses {}; install that font, or choose an \
             installed one in Settings > Appearance",
            tokens::TERMINAL_FONT_FAMILY
        ));
        if faults.missing_font_no_fallback() {
            text.glyph_fallback = false;
        }
    }
    // fontconfig is asked per character unless the planted fault `no-glyph-fallback` says not to; the faces of the
    // list are still tried.
    let no_lookup = faults.no_glyph_fallback();
    let mut fallbacks: Vec<String> = Vec::new();
    // The bundled symbols come right after the terminal font.
    let bundled =
        (!faults.bundled_symbols_dropped()).then(|| font_fallback::BUNDLED_SYMBOLS.to_owned());
    let fixed = font_fallback::FIXED_FALLBACKS
        .iter()
        .map(|f| (*f).to_owned());
    for family in system.into_iter().chain(bundled).chain(fixed) {
        if have(&family)
            && !family.eq_ignore_ascii_case(&text.family)
            && !fallbacks
                .iter()
                .any(|known| known.eq_ignore_ascii_case(&family))
        {
            fallbacks.push(family);
        }
    }
    if text.glyph_fallback {
        text.fallbacks = Arc::new(fallbacks);
    }
    if no_lookup {
        text.glyph_fallback = false;
    }
    // The planted fault `fallback-as-primary`: the first fallback face (the bundled symbols) draws everything.
    if faults.fallback_as_primary()
        && let Some(family) = text.fallbacks.first().cloned()
    {
        text.family = family.into();
    }
    (text, message)
}

/// The interface font, from the config with this window's defaults ([`with_window_defaults`]).
fn interface_font_family(config: &Config, is_set: &dyn Fn(&str) -> bool) -> SharedString {
    with_window_defaults(config, is_set).ui_font_family.into()
}

/// The font families the config uses: the interface font, the terminal font when `font_family` is set, and the
/// editor's when `editor_font_family` names one. Bundled or not; [`fonts`] loads only the bundled ones.
fn config_font_families(config: &Config, is_set: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut families = vec![interface_font_family(config, is_set).to_string()];
    if is_set("font_family") {
        families.push(config.font_family.clone());
    }
    families.extend(config.editor.font_family.clone());
    families
}

/// Gives the text system, at start, the bundled fonts the config uses and the ones every window needs.
fn load_config_fonts(
    config: &Config,
    is_set: &dyn Fn(&str) -> bool,
    cx: &App,
) -> Result<(), String> {
    let families = config_font_families(config, is_set);
    fonts::load_start(families.iter().map(String::as_str), cx)
}

/// Loads the bundled fonts a changed config uses that are not loaded yet (a family chosen in Settings).
pub(crate) fn ensure_config_fonts(config: &Config, is_set: &dyn Fn(&str) -> bool, cx: &App) {
    for family in config_font_families(config, is_set) {
        fonts::ensure(&family, cx);
    }
}

/// What the window says when it cannot reach its session server: the server's own reason, which the launcher reads
/// from what a failed server wrote (`boltty_client::session`). The `startup-error-hidden` fault puts back the bare timeout.
fn startup_message(message: String) -> String {
    if control_record::Faults::from_environment().startup_error_hidden() {
        "cannot connect to session server: server startup timed out".to_owned()
    } else {
        without_fix(message)
    }
}

/// A refused folder's message as the window gives it. The `config-error-no-fix` fault cuts off the part that says
/// how to fix it (from "; fix it with" or "; it must be"), as the messages read before they named their fix.
fn without_fix(message: String) -> String {
    if !control_record::Faults::from_environment().config_error_no_fix() {
        return message;
    }
    let cut = ["; fix it with", "; it must be"]
        .iter()
        .filter_map(|marker| message.find(marker))
        .min();
    match cut {
        Some(at) => message[..at].to_owned(),
        None => message,
    }
}

/// What a window needs before it has a session server: the config read, the fonts loaded, the theme chosen and the
/// record open. A local window gets its server right after; a remote one shows the connect view while ssh signs in,
/// then [`finish`] makes the main window from this and the remote server's client.
pub(crate) struct Prepared {
    size: (f32, f32),
    exec: Option<String>,
    overrides: StartupOverrides,
    config: Config,
    named: Vec<String>,
    faults: control_record::Faults,
    ai_off: bool,
    ask_ai: bool,
    text: TextSettings,
    start_notice: Vec<String>,
    rows: usize,
    cols: usize,
    trace: crate::frame_trace::FrameTrace,
    record: ControlRecord,
    config_file: Option<PathBuf>,
    themes: boltty_state::theme_store::ThemeStore,
    omarchy: omarchy_follow::Follow,
    theme: boltty_state::themes::Theme,
    session: Option<String>,
    window: Option<String>,
    reopened: bool,
}

impl Prepared {
    /// The control record, for the connect view's controls.
    pub(crate) fn record(&self) -> &ControlRecord {
        &self.record
    }

    /// The theme's colours and whether animations are on, for the connect view.
    pub(crate) fn look(&self) -> (boltty_state::themes::Colors, bool) {
        (self.theme.colors.clone(), self.config.animations)
    }
}

/// Reads the config, loads the fonts it uses and picks the theme: everything a window needs before its server.
fn prepare(args: &Arguments, config: Config, cx: &mut App) -> Result<Prepared, String> {
    let named = settings_names(args.config.as_deref());
    let faults = crate::control_record::Faults::from_environment();
    // AI features are on unless the file turns them off (Marc, 2026-11-29): a file without post_ai is on the default,
    // and one with neither post_ai nor ai_features_asked shows the first-start card. --post-ai keeps them off, and the
    // session server has the last word, as behind today's window: a server already holding them off keeps every
    // window it serves that way.
    let is_set = |name: &str| named.iter().any(|set| set == name);
    let ai_off = main_window::first_start::file_ai_off(&config, &is_set, faults);
    let ask_ai = main_window::first_start::asks(
        &is_set,
        settings_file_reads(args.config.as_deref()),
        args.overrides.post_ai,
        faults,
    );
    // Grayscale anti-aliasing, as today's window draws text: sub-pixel colour fringes would tint every glyph edge.
    cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
    // Only the bundled fonts this config uses are loaded; another one is loaded when it is chosen (fonts::ensure).
    load_config_fonts(&config, &is_set, cx)?;
    let text = text_settings(&config, &is_set);
    let (text, font_notice) = usable_text(text, &cx.text_system().all_font_names());
    if let Some(message) = &font_notice {
        eprintln!("boltty: {message}");
    }
    // `Config::load` has already written the ignored keys' sentence to the error output.
    let ignored_keys = unknown_keys_notice(args.config.as_deref());
    // Nor is a bad value or a broken file only said there; `Config::load` wrote its problem too.
    let problem = settings_problem(args.config.as_deref()).filter(|_| !faults.is("config-problem-silent"));
    let start_notice: Vec<String> = problem.into_iter().chain(font_notice).chain(ignored_keys).collect();
    controls::set_interface_font(interface_font_family(&config, &is_set));
    let line_height = text.line_height;
    // A first guess at the grid in logical pixels; the pane sends the exact size once the window is laid out.
    let cols = (((args.size.0 - 2.0 * PANE_PADDING) / (text.size * 0.6)) as usize).clamp(2, 1000);
    let rows =
        (((args.size.1 - 2.0 * PANE_PADDING) / (text.size * line_height)) as usize).clamp(1, 1000);
    let trace = crate::frame_trace::FrameTrace::from_env()
        .map_err(|e| format!("opening BOLTTY_FRAME_TRACE: {e}"))?;
    let record = ControlRecord::from_environment().map_err(|e| e.to_string())?;
    // The planted fault `marker-written` writes the old first-start marker into the state folder.
    if faults.marker_written()
        && let Some(folder) = boltty_state::platform::state_folder()
    {
        let _ = std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(folder.join("first-meeting"), b"1\n"));
    }
    let config_file = args
        .config
        .clone()
        .or_else(boltty_state::platform::settings_path);
    // "system" follows the desktop's colour scheme from the first frame.
    window_theme::set_desktop_appearance(cx.window_appearance(), faults);
    let themes = window_theme::open_store(config_file.as_deref())
        .map_err(|e| format!("opening the themes folder: {e}"))?;
    let omarchy = omarchy_follow::Follow::start(faults);
    let omarchy_theme = omarchy
        .in_use(&config, &is_set, faults)
        .then(|| omarchy.theme());
    let theme =
        window_theme::window_theme(&config, &is_set, &themes, None, omarchy_theme.as_ref())?;
    Ok(Prepared {
        size: args.size,
        exec: args.exec.clone(),
        overrides: args.overrides,
        config,
        named,
        faults,
        ai_off,
        ask_ai,
        text,
        start_notice,
        rows,
        cols,
        trace,
        record,
        config_file,
        themes,
        omarchy,
        theme,
        session: args.session.clone(),
        window: args.window.clone(),
        reopened: args.reopened,
    })
}

/// The session `name` names on the server, shown first in this window: its tab becomes the window's active one. Says
/// why when there is no such session (an older server without sessions has none either).
fn show_session(client: &Client, name: &str, place: &str) -> Result<String, String> {
    let missing = || format!("There is no session named {} on {place}.", clean_name(name));
    let found = client
        .exchange(3, "session_get", &json!({"name": name}))
        .map_err(|_| missing())?;
    let id = found["tab_id"].as_str().ok_or_else(missing)?.to_owned();
    let mut workspace = client
        .workspace_get()
        .map_err(|e| format!("reading the workspace: {}", e.message))?;
    let index = workspace
        .groups
        .iter()
        .position(|group| group.layout.leaves().contains(&id))
        .ok_or_else(missing)?;
    workspace.active = index;
    client
        .workspace_set(&workspace)
        .map_err(|e| format!("showing the session {}: {}", clean_name(name), e.message))?;
    Ok(id)
}

/// A session name as a notice says it: control and bidirectional characters replaced, at most 64 characters.
fn clean_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            let bidi = matches!(c, '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
            if c.is_control() || bidi { '\u{fffd}' } else { c }
        })
        .take(64)
        .collect()
}

/// The window's own settings, from what [`prepare`] read and the session server it talks to through `client`: a
/// local one at `socket`, or a host's over ssh (`remote`).
pub(crate) fn finish(
    prepared: Prepared,
    client: Client,
    socket: PathBuf,
    remote: Option<main_window::Remote>,
) -> Result<WindowSetup, String> {
    let Prepared {
        size: _,
        exec,
        overrides,
        config,
        named,
        faults,
        ai_off,
        ask_ai,
        text,
        mut start_notice,
        rows,
        cols,
        trace,
        record,
        config_file,
        themes,
        omarchy,
        theme,
        session,
        window,
        reopened,
    } = prepared;
    // Each window is a client of its own to the server, with its own window group of tabs (windows.rs): it claims
    // the group --window names, else the last session's windows come back, else it gets a new one. The lanes it forks
    // later name themselves the same. A window that cannot claim its group (open in another window) does not open.
    let every_tab = config.window_tabs == boltty_state::config::WindowTabs::All;
    main_window::claim_window(
        &client,
        &window_client_id(),
        window.as_deref(),
        every_tab,
        config.reopen_windows && remote.is_none(),
        &socket,
        config_file.as_deref(),
    )?;
    // Ended by a signal (a logout, say), the window closes its group as a window close does, so the next window takes
    // it back at once.
    main_window::close_on_signal(&client);
    let policy = client
        .exchange(
            4,
            "post_ai",
            &json!({"enabled": ai_off || overrides.post_ai, "force": overrides.post_ai}),
        )
        .map_err(|e| {
            format!(
                "asking the session server whether AI features are on: {}",
                e.message
            )
        })?;
    let post_ai = policy["post_ai"]
        .as_bool()
        .ok_or("the session server's reply on AI features has no post_ai flag")?;
    // AI help's models and settings go to the session server, which asks the models; keys stay in the keyring. A
    // remote window offers no AI help yet, so a host's server is never given this computer's models. The planted
    // fault `postai-calls-model` sends them in Post-AI mode too, so a model can be asked there.
    let calls_anyway = faults.postai_calls_model();
    if remote.is_none()
        && (!post_ai || calls_anyway)
        && let Err(error) = client.exchange(4, "ai_models_set", &config.ai.to_json())
    {
        eprintln!("boltty: AI help settings: {}", error.message);
    }
    // A session server that runs another executable (an older build its shells kept alive after an update) keeps that
    // build's behaviour: the notice says to restart it. The planted fault `build-notice-off` leaves it out. A host's
    // server is compared with nothing here.
    let build_notice = (remote.is_none() && !faults.build_notice_off())
        .then(|| boltty_client::session::server_build_notice(&client))
        .flatten();
    if let Some(message) = &build_notice {
        eprintln!("boltty: {message}");
        start_notice.push(message.clone());
    }
    let mut start_notice = (!start_notice.is_empty()).then(|| start_notice.join(". "));
    // The workspace needs a tab to show: the session's own when it has one, else a new one, which on a server that
    // takes it is told the window's appearance and, the first time Boltty runs, draws the logo before its shell.
    let takes_extras = server_takes_extras(&client);
    let extras = RunExtras {
        appearance: takes_extras.then_some(theme.appearance.as_str()),
        logo_first: false,
    };
    let local = remote.is_none();
    let (mut tab, mut opened) = open_tab(&client, exec.as_deref(), rows, cols, extras, || {
        local && first_start_logo(&config, takes_extras, faults)
    })?;
    // --session: that session's tab first (the planted fault `session-ignored` leaves the window as it opened).
    if let Some(name) = session.as_deref().filter(|_| !faults.is("session-ignored")) {
        let place = remote
            .as_ref()
            .map_or("this computer's session server".to_owned(), |remote| {
                remote.host.clone()
            });
        match show_session(&client, name, &place) {
            Ok(id) => {
                tab = id;
                opened = false;
            }
            Err(why) => {
                start_notice = Some(
                    start_notice
                        .take()
                        .map_or(why.clone(), |before| format!("{before}. {why}")),
                )
            }
        }
    }
    let colors = theme.colors.clone();
    let gnome_blink = boltty_state::platform::gnome_cursor_blink();
    let live = LiveSettings::from_config(&config);
    smooth_scroll::configure(config.smooth_scrolling, config.animations);
    window_frame::configure(config.window_buttons);
    Ok(WindowSetup {
        reopened,
        client,
        palette: Palette::from_config(&config, &theme),
        text,
        trace: shared_trace(trace),
        blink: Blink::from_config(&config, gnome_blink),
        kit: Kit::new(record, colors.clone(), config.animations),
        colors,
        post_ai,
        ask_ai,
        file_ai_off: ai_off,
        overrides,
        gnome_blink,
        live,
        themes,
        omarchy,
        // A pane started with --exec stays open after its command ends; a shell's pane closes when its shell exits.
        exec_tab: exec.is_some().then_some(tab),
        tools_open: config.tools_panel,
        tools: config.tools.clone(),
        agent_programs: config.agents.clone(),
        agent_pane_access: config.agent_pane_access,
        command_input: overrides.editor_mode(&config),
        line_input_programs: config.line_input_programs.clone(),
        history_ctrl_r: config.history_ctrl_r,
        compose: pane::compose_settings(&config),
        close_without_asking: config.close_without_asking.clone(),
        worktree_folder: config.worktree_folder.clone(),
        start_notice,
        build_notice,
        run_extras: takes_extras,
        appearance: theme.appearance,
        // A new window opens with the panes the config asks for (one by default); a restored layout keeps its own.
        // The `two-panes-at-start` fault opens two when the file does not say, as the default did before.
        opens_with: if !opened {
            1
        } else if faults.two_panes_at_start() && !named.iter().any(|set| set == "new_window_panes")
        {
            2
        } else {
            config.new_window_panes
        },
        syntax: editor_pane::syntax_colors(&theme),
        tree_lines: tree_lines::Looks {
            side_tabs: config.side_tab_lines,
            files_tree: config.files_tree_lines,
            colours: tree_lines::Colours::of(&theme),
        },
        editor_settings: config.editor.clone(),
        language_servers: config.language_servers.clone(),
        lsp_restarts: config.lsp.restarts,
        tab_style: config.tab_style,
        tab_groups: config.tab_groups,
        side_tabs_side: config.side_tabs_side,
        tools_panel_side: config.tools_panel_side,
        side_panel_order: config.side_panel_order,
        config_file,
        socket,
        remote,
    })
}

/// The window's options: its size, title and application id.
pub(crate) fn window_options(sides: (f32, f32), title: &str) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.0), px(0.0)),
            size(px(sides.0), px(sides.1)),
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some(title.to_owned().into()),
            ..TitlebarOptions::default()
        }),
        app_id: Some(APP_ID.into()),
        ..WindowOptions::default()
    }
}

/// Why a window inside a pane of a session server does not open, and what to do instead.
fn in_pane_refusal(above: &boltty_core::platform::ServerAbove) -> String {
    let server = match above {
        boltty_core::platform::ServerAbove::Socket(socket) => format!("session server at {}", socket.display()),
        boltty_core::platform::ServerAbove::MarkedCgroup(cgroup) => format!("a session server's unit, cgroup {cgroup}"),
    };
    format!(
        "cannot open a window inside a Boltty pane ({server}). Open Boltty from your desktop's app menu, or from a \
         terminal outside Boltty."
    )
}

fn start_window(args: Arguments, cx: &mut App) -> Result<(), String> {
    // A window inside a pane of a session server would be no server's owner, so it does not open: it says why and
    // how to open Boltty instead. The planted fault `window-opens-in-pane` opens it anyway.
    if args.connect.is_none()
        && !control_record::Faults::from_environment().is("window-opens-in-pane")
        && let Ok(Some(above)) = boltty_core::platform::server_above_self()
    {
        return Err(in_pane_refusal(&above));
    }
    // On a host, --instance names the server there; here it is resolved with --socket and the settings file.
    if args.connect.is_some()
        && let Some(name) = &args.instance
    {
        boltty_client::remote::set_remote_instance(name);
    }
    let socket = match (&args.socket, &args.instance) {
        (_, Some(_)) | (Some(_), None) if args.connect.is_none() => {
            boltty_client::instance::resolve_configured(args.socket.clone(), args.instance.as_deref(), args.config.as_deref())
                .map_err(|error| error.to_string())?
                .socket
        }
        (Some(path), _) => path.clone(),
        (None, _) => boltty_core::platform::default_socket()
            .map_err(|e| without_fix(format!("finding the session socket: {e}")))?,
    };
    // A window for a host opens at once and connects in its connect view (connect_view.rs).
    if let Some(host) = args.connect.clone() {
        let config = Config::load(args.config.as_deref())?;
        let prepared = prepare(&args, config, cx)?;
        let size = prepared.size;
        return cx
            .open_window(
                window_options(size, &format!("{host} \u{b7} {TITLE}")),
                |window, cx| {
                    cx.new(|cx| connect_view::ConnectView::new(host, prepared, socket, window, cx))
                },
            )
            .map(|_| ())
            .map_err(|e| format!("opening the window: {e}"));
    }
    let config = Config::load(args.config.as_deref())?;
    // The session server restores its own tabs after a restart and keeps them saved; the window restores nothing.
    let client = boltty_client::session::prepare_window_configured(
        &socket,
        None,
        args.config.as_deref(),
        args.overrides,
    )
    .map_err(startup_message)?;
    let prepared = prepare(&args, config, cx)?;
    let setup = finish(prepared, client, socket, None)?;
    cx.open_window(window_options(args.size, TITLE), |window, cx| {
        cx.new(|cx| MainWindow::new(setup, window, cx))
    })
    .map(|_| ())
    .map_err(|e| format!("opening the window: {e}"))
}

fn main() -> ExitCode {
    // ssh asking a question through Boltty (askpass.rs): before anything else, since ssh passes its prompt as the only
    // argument. The answer goes to ssh on standard output; a cancel ends with status 1, which ssh takes as no answer.
    if let Some(socket) =
        std::env::var_os(boltty_client::askpass::ENV).filter(|path| !path.is_empty())
    {
        let prompt = std::env::args().nth(1).unwrap_or_default();
        return match boltty_client::askpass::ask(std::path::Path::new(&socket), &prompt) {
            Ok(Some(answer)) => {
                println!("{answer}");
                ExitCode::SUCCESS
            }
            Ok(None) => ExitCode::FAILURE,
            Err(error) => {
                eprintln!("boltty: cannot ask through Boltty: {error}");
                ExitCode::FAILURE
            }
        };
    }
    // The session faults the window's own process reads, including `open-files-default` before raising the limit.
    #[cfg(feature = "control-faults")]
    if let Ok(
        name @ ("stale-socket-refused" | "workspace-name-null" | "open-files-default" | "worktree-own-project"
        | "trusts-gitdir-file" | "program-notice-markup"),
    ) = std::env::var("BOLTTY_CONTROL_FAULT").as_deref()
    {
        boltty_core::faults::plant(name);
    }
    boltty_core::platform::raise_open_files();
    // The editor's file reading takes its planted fault from boltty-edit's own variable.
    #[cfg(feature = "control-faults")]
    if std::env::var("BOLTTY_CONTROL_FAULT").as_deref() == Ok("binary-opened") {
        // SAFETY: nothing else runs yet in this process, so no other thread reads the environment while it changes.
        unsafe { std::env::set_var("BOLTTY_EDIT_FAULT", "binary-opened") };
    }
    let args = match parse_arguments() {
        Ok(args) => args,
        Err(Refused::Unknown(argument)) => {
            eprintln!(
                "boltty: unknown argument: {argument}\nCommands are in boltty-cli (boltty-cli --help)."
            );
            return ExitCode::from(2);
        }
        Err(Refused::Value(message)) => {
            eprintln!("boltty: {message}");
            return ExitCode::from(2);
        }
    };
    gpui_platform::application().run(move |cx| {
        if let Err(message) = start_window(args, cx) {
            eprintln!("boltty: {message}");
            // No window was opened, and quitting from inside the start callback does not end gpui-ce's event loop
            // on X11 (the process stayed with no window), so it ends here.
            std::process::exit(1);
        }
    });
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_table_holds_this_windows_own_defaults() {
        // The settings the window gives defaults of its own (with_window_defaults) are in config::DEFAULTS with
        // those values, so Settings and Reset show what the window uses for a key the file leaves out.
        let used = with_window_defaults(&Config::window_defaults(), &|_| false);
        let table = |key: &str| {
            let setting = boltty_state::config::default_of(key)
                .unwrap_or_else(|| panic!("{key} has no default"));
            assert!(
                setting.window,
                "{key} is not marked as the window's own default"
            );
            setting.default.json()
        };
        assert_eq!(table("font_family"), json!(used.font_family));
        assert_eq!(table("ui_font_family"), json!(used.ui_font_family));
        assert_eq!(table("font_size").as_f64(), Some(f64::from(used.font_size)));
        assert_eq!(
            table("cell_height_scale").as_f64().map(|n| n as f32),
            Some(used.cell_height_scale)
        );
        assert_eq!(table("theme_dark"), json!(used.theme_dark));
        assert_eq!(table("theme_light"), json!(used.theme_light));
        let own: Vec<&str> = boltty_state::config::DEFAULTS
            .iter()
            .filter(|s| s.window)
            .map(|s| s.key)
            .collect();
        assert_eq!(
            own,
            [
                "font_size",
                "font_family",
                "ui_font_family",
                "cell_height_scale",
                "theme_dark",
                "theme_light"
            ]
        );
    }

    #[test]
    fn the_terminal_text_defaults_to_the_rulebooks_font() {
        // The old window's defaults (Geist Mono 11 pt, 1.25) do not apply to a file that sets nothing.
        let config = Config::window_from_json("{}").expect("an empty config is valid");
        // An unset font_family is left empty here and becomes the bundled JetBrains Mono in usable_text.
        let installed = vec!["JetBrains Mono".to_owned(), "DejaVu Sans Mono".to_owned()];
        let (unset, _) = usable_text(text_settings(&config, &|_| false), &installed);
        assert_eq!(
            (unset.family.as_ref(), unset.size, unset.line_height),
            ("JetBrains Mono", 16.0, 1.2)
        );
        let set = Config::window_from_json(
            r#"{"font_family":"IBM Plex Mono","font_size_pt":12,"cell_height_scale":1.3}"#,
        )
        .expect("the config is valid");
        let all = text_settings(&set, &|_| true);
        assert_eq!(
            (all.family.as_ref(), all.size, all.line_height),
            ("IBM Plex Mono", 16.0, 1.3)
        );
    }

    #[test]
    fn a_font_family_that_is_not_installed_gives_way_to_the_bundled_one() {
        let config = Config::window_from_json(r#"{"font_family":"IBM Plex Mono"}"#)
            .expect("the config is valid");
        let installed = ["Inter".to_owned(), "JetBrains Mono".to_owned()];
        let (text, message) = usable_text(text_settings(&config, &|_| true), &installed);
        assert_eq!(text.family.as_ref(), "JetBrains Mono");
        assert_eq!(
            message.as_deref(),
            Some(
                "font_family \"IBM Plex Mono\" is not installed, so the terminal uses JetBrains Mono; install that \
                 font, or choose an installed one in Settings > Appearance"
            )
        );
        let config = Config::window_from_json(r#"{"font_family":"jetbrains mono"}"#)
            .expect("the config is valid");
        let (text, message) = usable_text(text_settings(&config, &|_| true), &installed);
        assert_eq!((text.family.as_ref(), message), ("jetbrains mono", None));
    }

    #[test]
    fn settings_show_the_window_defaults_for_what_the_file_leaves_out() {
        // Config's own defaults are the old window's: Geist Mono 14.67 px, 1.25, Geist.
        let config = Config::window_from_json("{}").expect("an empty config is valid");
        let shown = with_window_defaults(&config, &|_| false);
        assert_eq!(
            (
                shown.font_family.as_str(),
                shown.font_size,
                shown.font_size_pt,
                shown.cell_height_scale,
                shown.ui_font_family.as_str(),
            ),
            ("JetBrains Mono", 16.0, 12.0, 1.2, "Inter")
        );
        let set = Config::window_from_json(
            r#"{"font_size":20,"ui_font_family":"Liberation Serif","cell_height_scale":1.5}"#,
        )
        .expect("the config is valid");
        let kept = with_window_defaults(&set, &|name| {
            ["font_size", "ui_font_family", "cell_height_scale"].contains(&name)
        });
        assert_eq!(
            (
                kept.font_size,
                kept.cell_height_scale,
                kept.ui_font_family.as_str()
            ),
            (20.0, 1.5, "Liberation Serif")
        );
    }
}
