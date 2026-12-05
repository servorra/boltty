//! boltty-gui: one window with one terminal pane, drawn with gpui-ce, as a client of Boltty's session server.
//!
//! ```text
//!   boltty-gui [--config FILE] [--size WxH] [--exec "CMD"] [--socket PATH] [--post-ai]
//!   boltty-gui --server --socket PATH [--config FILE] [--post-ai]
//!   boltty-gui --print-defaults
//!   boltty-gui server stop|restart|status [--socket PATH]
//! ```
//!
//! The window starts the session server from its own executable when none is running, exactly as today's
//! window does. --size is the window's size in logical pixels; --exec runs CMD with bash -c instead of the
//! user's shell, and the pane stays open after it ends.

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
// Item by item, the window chrome uses the rest of the control set and the icons.
#[allow(dead_code)]
mod control_look;
mod control_record;
#[allow(dead_code)]
mod controls;
mod editor_pane;
mod font_fallback;
mod fonts;
mod glyphs;
mod grid_element;
mod hook;
#[allow(dead_code)]
mod icons;
mod images;
mod keys;
mod link;
mod logo;
mod main_window;
mod palette;
mod pane;
// The floating screens use the rest of the popover; until each is in, the test popover uses some of it.
#[allow(dead_code)]
mod popover;
mod request_log;
mod server_command;
mod settings;
mod theme_card;
// The controls and the window chrome use the rest of the table.
mod omarchy_follow;
#[allow(dead_code)]
mod tokens;
mod tree_lines;
mod window_theme;

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
};

use boltty::config::{Config, StartupOverrides};
use boltty::window_tools::RunExtras;
use boltty_api::Client;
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

const TITLE: &str = "boltty-gui";
/// The window's application id: xdg_toplevel app_id on Wayland, WM_CLASS on X11. It matches the desktop file's
/// StartupWMClass and the icon name, so a panel or taskbar finds the entry and the icon for the window.
const APP_ID: &str = "boltty";
const DEFAULT_SIZE: (f32, f32) = (1240.0, 760.0);

struct Arguments {
    server: bool,
    socket: Option<PathBuf>,
    config: Option<PathBuf>,
    size: (f32, f32),
    exec: Option<String>,
    overrides: StartupOverrides,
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

fn parse_arguments() -> Result<Arguments, String> {
    let mut args = Arguments {
        server: false,
        socket: None,
        config: None,
        size: DEFAULT_SIZE,
        exec: None,
        overrides: StartupOverrides::default(),
    };
    let mut items = std::env::args().skip(1);
    while let Some(item) = items.next() {
        let mut value = |name: &str| items.next().ok_or_else(|| format!("{name} needs a value"));
        match item.as_str() {
            "--server" => args.server = true,
            "--socket" => args.socket = Some(PathBuf::from(value("--socket")?)),
            "--config" => args.config = Some(PathBuf::from(value("--config")?)),
            "--size" => args.size = parse_size(&value("--size")?)?,
            "--exec" => args.exec = Some(value("--exec")?),
            "--version" => {
                println!("{TITLE} {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            // Every Settings row's default as one JSON object {key: default}, the values Reset goes back to.
            "--print-defaults" => {
                println!(
                    "{}",
                    serde_json::Value::Object(boltty::config::defaults_json())
                );
                std::process::exit(0);
            }
            flag if args.overrides.parse_flag(flag) => {}
            other => {
                return Err(format!(
                    "unknown argument {other}; see the usage at the top of main.rs"
                ));
            }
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
                boltty::window_tools::new_terminal_extra(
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

/// The settings the settings file sets itself, by name, so a value it leaves out takes boltty-gui's own default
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
/// from what a failed server wrote (`boltty::session`). The `startup-error-hidden` fault puts back the bare timeout.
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

fn start_window(args: Arguments, cx: &mut App) -> Result<(), String> {
    // The session faults the window's own process reads: with `stale-socket-refused` a stale socket starts no server,
    // and with `workspace-name-null` the workspace the window sends names unnamed tabs as null.
    #[cfg(feature = "control-faults")]
    if let Ok(name @ ("stale-socket-refused" | "workspace-name-null")) =
        std::env::var("BOLTTY_CONTROL_FAULT").as_deref()
    {
        boltty_core::faults::plant(name);
    }
    let socket = match args.socket {
        Some(path) => path,
        None => boltty_core::platform::default_socket()
            .map_err(|e| without_fix(format!("finding the session socket: {e}")))?,
    };
    let config = Config::load(args.config.as_deref())?;
    // With restore_layout on, a fresh session reopens the saved tabs and splits, and the window keeps the file current.
    let layout_file = boltty::layout_store::default_path().filter(|_| config.restore_layout);
    let client = boltty::session::prepare_window_configured(
        &socket,
        layout_file.as_deref(),
        args.config.as_deref(),
        args.overrides,
    )
    .map_err(startup_message)?;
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
    let policy = client
        .exchange(
            4,
            "post_ai",
            &json!({"enabled": ai_off || args.overrides.post_ai, "force": args.overrides.post_ai}),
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
    // AI help's models and settings go to the session server, which asks the models; keys stay in the keyring.
    // The planted fault `postai-calls-model` sends them in Post-AI mode too, so a model can be asked there.
    let calls_anyway = faults.postai_calls_model();
    if (!post_ai || calls_anyway)
        && let Err(error) = client.exchange(4, "ai_models_set", &config.ai.to_json())
    {
        eprintln!("boltty: AI help settings: {}", error.message);
    }
    // Grayscale anti-aliasing, as today's window draws text: sub-pixel colour fringes would tint every glyph edge.
    cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
    // Only the bundled fonts this config uses are loaded; another one is loaded when it is chosen (fonts::ensure).
    load_config_fonts(&config, &|name| named.iter().any(|set| set == name), cx)?;
    let text = text_settings(&config, &|name| named.iter().any(|set| set == name));
    let (text, font_notice) = usable_text(text, &cx.text_system().all_font_names());
    if let Some(message) = &font_notice {
        eprintln!("boltty: {message}");
    }
    // `Config::load` has already written the ignored keys' sentence to the error output.
    let ignored_keys = unknown_keys_notice(args.config.as_deref());
    let mut start_notice: Vec<String> = font_notice.into_iter().chain(ignored_keys).collect();
    controls::set_interface_font(interface_font_family(&config, &|name| {
        named.iter().any(|set| set == name)
    }));
    let line_height = text.line_height;
    // A first guess at the grid in logical pixels; the pane sends the exact size once the window is laid out.
    let cols = (((args.size.0 - 2.0 * PANE_PADDING) / (text.size * 0.6)) as usize).clamp(2, 1000);
    let rows =
        (((args.size.1 - 2.0 * PANE_PADDING) / (text.size * line_height)) as usize).clamp(1, 1000);
    let trace = boltty::frame_trace::FrameTrace::from_env()
        .map_err(|e| format!("opening BOLTTY_FRAME_TRACE: {e}"))?;
    let record = ControlRecord::from_environment().map_err(|e| e.to_string())?;
    // The planted fault `marker-written` writes the old first-start marker into the state folder.
    if control_record::Faults::from_environment().marker_written()
        && let Some(folder) = boltty_state::platform::state_folder()
    {
        let _ = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(folder.join("first-meeting"), b"1\n"));
    }
    let config_file = args
        .config
        .clone()
        .or_else(boltty_state::platform::settings_path);
    let themes = window_theme::open_store(config_file.as_deref())
        .map_err(|e| format!("opening the themes folder: {e}"))?;
    let omarchy = omarchy_follow::Follow::start(faults);
    let omarchy_theme = omarchy
        .in_use(&config, &|name| named.iter().any(|set| set == name), faults)
        .then(|| omarchy.theme());
    // A chosen theme file that still holds a retired colour loads, and the colour is named.
    let chosen: Vec<String> = [("theme_dark", &config.theme_dark), ("theme_light", &config.theme_light)]
        .into_iter()
        .filter(|(key, _)| named.iter().any(|set| set.as_str() == *key))
        .map(|(_, id)| id.clone())
        .collect();
    if let Some(message) = themes.retired_notice(&chosen) {
        eprintln!("boltty: {message}");
        start_notice.push(message);
    }
    // A session server that runs another executable (an older build its shells kept alive after an update) keeps that
    // build's behaviour: the notice says to restart it. The planted fault `build-notice-off` leaves it out.
    if !faults.build_notice_off()
        && let Some(message) = boltty::session::server_build_notice(&client)
    {
        eprintln!("boltty: {message}");
        start_notice.push(message);
    }
    let start_notice = (!start_notice.is_empty()).then(|| start_notice.join(". "));
    let theme = window_theme::window_theme(
        &config,
        &|name| named.iter().any(|set| set == name),
        &themes,
        None,
        omarchy_theme.as_ref(),
    )?;
    // The workspace needs a tab to show: the session's own when it has one, else a new one, which on a server that
    // takes it is told the window's appearance and, the first time Boltty runs, draws the logo before its shell.
    let takes_extras = server_takes_extras(&client);
    let extras = RunExtras {
        appearance: takes_extras.then_some(theme.appearance.as_str()),
        logo_first: false,
    };
    let (tab, opened) = open_tab(&client, args.exec.as_deref(), rows, cols, extras, || {
        first_start_logo(&config, takes_extras, faults)
    })?;
    let colors = theme.colors.clone();
    let gnome_blink = boltty_state::platform::gnome_cursor_blink();
    let live = LiveSettings::from_config(&config);
    let setup = WindowSetup {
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
        overrides: args.overrides,
        gnome_blink,
        live,
        themes,
        omarchy,
        // A pane started with --exec stays open after its command ends; a shell's pane closes when its shell exits.
        exec_tab: args.exec.is_some().then_some(tab),
        tools_open: config.tools_panel,
        tools: config.tools.clone(),
        agent_programs: config.agents.clone(),
        agent_pane_access: config.agent_pane_access,
        command_input: args.overrides.editor_mode(&config),
        line_input_programs: config.line_input_programs.clone(),
        history_ctrl_r: config.history_ctrl_r,
        compose: pane::compose_settings(&config),
        close_without_asking: config.close_without_asking.clone(),
        worktree_folder: config.worktree_folder.clone(),
        start_notice,
        run_extras: takes_extras,
        appearance: theme.appearance,
        // A new window opens with the panes the config asks for (one by default); a restored layout keeps its own.
        // The `two-panes-at-start` fault opens two when the file does not say, as the default did before.
        opens_with: if !opened {
            1
        } else if control_record::Faults::from_environment().two_panes_at_start()
            && !named.iter().any(|set| set == "new_window_panes")
        {
            2
        } else {
            config.new_window_panes
        },
        layout_file: layout_file.map(|file| (file, socket.clone())),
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
        socket: socket.clone(),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.0), px(0.0)),
            size(px(args.size.0), px(args.size.1)),
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some(TITLE.into()),
            ..TitlebarOptions::default()
        }),
        app_id: Some(APP_ID.into()),
        ..WindowOptions::default()
    };
    cx.open_window(options, |window, cx| {
        cx.new(|cx| MainWindow::new(setup, window, cx))
    })
    .map(|_| ())
    .map_err(|e| format!("opening the window: {e}"))
}

fn main() -> ExitCode {
    // `boltty-gui +logo ...`: the logo in the terminal, no window (logo.rs). It is looked for first and its arguments
    // are taken as they are, since `--then` passes a program's command line on, which need not be UTF-8.
    let os_args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if os_args.first().and_then(|arg| arg.to_str()) == Some("+logo") {
        return logo::run(&os_args[1..]);
    }
    // `boltty-gui hook ask ...`: an agent's permission hook, answered by a click in the window (hook.rs).
    let raw: Vec<String> = std::env::args().skip(1).collect();
    // The editor's file reading takes its planted fault from boltty-edit's own variable.
    #[cfg(feature = "control-faults")]
    if std::env::var("BOLTTY_CONTROL_FAULT").as_deref() == Ok("binary-opened") {
        // SAFETY: nothing else runs yet in this process, so no other thread reads the environment while it changes.
        unsafe { std::env::set_var("BOLTTY_EDIT_FAULT", "binary-opened") };
    }
    if raw.first().map(String::as_str) == Some("hook") {
        return hook::run(&raw[1..]);
    }
    // `boltty-gui server stop|restart|status`: the session server from the command line (server_command.rs).
    if raw.first().map(String::as_str) == Some("server") {
        return server_command::run(&raw[1..]);
    }
    let args = match parse_arguments() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{TITLE}: {message}");
            return ExitCode::from(2);
        }
    };
    if args.server {
        let Some(socket) = &args.socket else {
            eprintln!("{TITLE}: --server needs --socket PATH");
            return ExitCode::from(2);
        };
        // The planted resize fault: the shells this server starts repaint their prompt after a resize, on top of
        // the grid's own reflow, as fish did before `fish_handle_reflow=0` was passed to it.
        // The server's own planted faults (images, notifications read in boltty-core) come from the same variable.
        #[cfg(feature = "control-faults")]
        if let Ok(name) = std::env::var("BOLTTY_CONTROL_FAULT") {
            boltty_core::faults::plant(&name);
        }
        // This program draws Boltty's logo (`+logo`), so the server can start a first-start tab with it.
        if let Ok(program) = std::env::current_exe() {
            boltty_core::shell::set_logo_program(program);
        }
        if control_record::Faults::from_environment().resize_junk() {
            // SAFETY: nothing else runs yet in this process (the server starts its threads below), so no other
            // thread reads the environment while it changes.
            unsafe { std::env::set_var("fish_handle_reflow", "1") };
        }
        if control_record::Faults::from_environment().shell_cleanup_ignores_use() {
            boltty_core::shell::plant_cleanup_ignores_use();
        }
        // Programs in the panes find this server through BOLTTY_SOCKET (`boltty-gui hook ask` does), also when it
        // runs on a socket other than the default one.
        // SAFETY: nothing else runs yet in this process (the server starts its threads below), so no other thread
        // reads the environment while it changes.
        unsafe { std::env::set_var("BOLTTY_SOCKET", socket) };
        return match boltty::session::run_server_configured(
            socket,
            args.config.as_deref(),
            args.overrides,
        ) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("{TITLE}: {message}");
                ExitCode::FAILURE
            }
        };
    }
    gpui_platform::application().run(move |cx| {
        if let Err(message) = start_window(args, cx) {
            eprintln!("{TITLE}: {message}");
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
            let setting =
                boltty::config::default_of(key).unwrap_or_else(|| panic!("{key} has no default"));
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
        let own: Vec<&str> = boltty::config::DEFAULTS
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
