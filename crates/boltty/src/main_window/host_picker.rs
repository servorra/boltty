//! Connect to host…: a picker in the window's popover (the palette's "Connect to host…" and the app menu's).
//!
//! It lists the recent hosts, newest first with when they were last used, then the `Host` names of the user's ssh
//! config (patterns with `*` or `?` and negations left out). What is typed filters both and can be connected to as it
//! is (an "as typed" row first). A name that is empty, starts with `-`, or holds a space or a control character is
//! refused, and the field says why; Enter then opens nothing. Enter on a row opens a new window for that host (this
//! window stays as it is); the arrows move, Esc closes. The recent list is written by each remote window once it is
//! connected (`remember`).
//!
//! Record: screen `connect-picker` with a list-row per host (`label` the host, `detail` the date word, "From your ssh
//! config" or "as typed"), landmarks `connect-field-error` {text} and `connect-hint` {text}.

use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use boltty_state::list_selection::ListKey;
use gpui::{
    AnyElement, Context, FontWeight, IntoElement, KeyDownEvent, ParentElement, Styled, Window, div,
    px,
};

use super::{MainWindow, SCREEN as MAIN_SCREEN, chord_of};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    popover::{Area, Opener, Placement},
    tokens as t,
};

/// The picker's screen in the control record.
pub(super) const SCREEN: &str = "connect-picker";
const ROWS: Group = Group::vertical("connect-picker-rows");
const FIRST_ROW_ID: u32 = 300;
/// How many recent hosts are kept.
const RECENT_KEPT: usize = 10;
const CONFIG_SECTION: &str = "From your ssh config";
const RECENT_SECTION: &str = "Recent";
const TYPED: &str = "as typed";
const HINT: &str = "Type a host name or user@host, then press Enter.";
const PLACEHOLDER: &str = "Host name or user@host";
const FOOTER: &str = "Your ssh config decides the user, port, keys and jump hosts. Enter connects in a new window \u{b7} \
                      Esc closes";
const STARTS_WITH_DASH: &str = "A host name cannot start with \u{201c}-\u{201d}.";
const SPACE_OR_CONTROL: &str = "A host name cannot hold spaces or control characters.";

/// What the open picker keeps: what was typed, and the hosts it offers.
#[derive(Default)]
pub(super) struct HostPicker {
    typed: String,
    /// Recent hosts, newest first, with when each was last used (seconds since the epoch).
    recent: Vec<(String, u64)>,
    /// The ssh config's Host names, in the file's order.
    config: Vec<String>,
}

/// One row: the host, the words at its end and the section it is listed under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub host: String,
    pub note: String,
    pub section: &'static str,
}

/// Why `typed` cannot be connected to, in the picker's words, if it cannot. Empty is not refused: it lists all.
pub(super) fn refusal(typed: &str) -> Option<&'static str> {
    if typed.starts_with('-') {
        Some(STARTS_WITH_DASH)
    } else if typed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        Some(SPACE_OR_CONTROL)
    } else {
        None
    }
}

/// The `Host` names of an ssh config's text: patterns (`*`, `?`) and negations (`!`) are left out, and so is a
/// name seen before. `patterns` keeps the patterns (the planted fault `picker-pattern-hosts`).
pub(super) fn config_hosts(text: &str, patterns: bool) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let (keyword, rest) = match line.split_once(|c: char| c.is_whitespace() || c == '=') {
            Some(split) => split,
            None => continue,
        };
        if !keyword.eq_ignore_ascii_case("host") {
            continue;
        }
        for name in rest
            .trim_start_matches(|c: char| c.is_whitespace() || c == '=')
            .split_whitespace()
        {
            let pattern = name.contains(['*', '?']) || name.starts_with('!');
            if (pattern && !patterns) || hosts.iter().any(|known| known == name) {
                continue;
            }
            hosts.push(name.to_owned());
        }
    }
    hosts
}

/// When a host was last used, as the picker says it: "today", "yesterday" or "N days ago", by this computer's
/// calendar.
pub(super) fn when(used: u64, now: u64) -> String {
    let day = |seconds: u64| -> i64 {
        let time = libc::time_t::try_from(seconds).unwrap_or(0);
        // SAFETY: localtime_r writes only the tm it is given.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        unsafe { libc::localtime_r(&time, &mut tm) };
        // Days since the epoch in local time: the offset folds the zone in.
        (seconds as i64 + tm.tm_gmtoff) / 86_400
    };
    match day(now) - day(used) {
        days if days <= 0 => "today".to_owned(),
        1 => "yesterday".to_owned(),
        days => format!("{days} days ago"),
    }
}

/// The picker's rows for `typed`: as typed first (when it is not listed), then the recent hosts, then the config's
/// that are not recent, each holding what was typed. None when `typed` is refused.
pub(super) fn rows(typed: &str, recent: &[(String, u64)], config: &[String], now: u64) -> Vec<Row> {
    if refusal(typed).is_some() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let listed = |host: &str| {
        recent.iter().any(|(known, _)| known == host) || config.iter().any(|known| known == host)
    };
    if !typed.is_empty() && !listed(typed) {
        out.push(Row {
            host: typed.to_owned(),
            note: TYPED.to_owned(),
            section: TYPED,
        });
    }
    for (host, used) in recent.iter().filter(|(host, _)| host.contains(typed)) {
        out.push(Row {
            host: host.clone(),
            note: when(*used, now),
            section: RECENT_SECTION,
        });
    }
    for host in config
        .iter()
        .filter(|host| host.contains(typed) && !recent.iter().any(|(known, _)| known == *host))
    {
        out.push(Row {
            host: host.clone(),
            note: CONFIG_SECTION.to_owned(),
            section: CONFIG_SECTION,
        });
    }
    out
}

/// The file of recent hosts in Boltty's state folder.
fn recent_file() -> Option<PathBuf> {
    boltty_state::platform::state_folder().map(|folder| folder.join("recent-hosts"))
}

/// The recent hosts, newest first: one "SECONDS HOST" per line.
fn read_recent(file: &Path) -> Vec<(String, u64)> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let (seconds, host) = line.split_once(' ')?;
            (crate::main_window::host_picker::refusal(host).is_none() && !host.is_empty())
                .then(|| Some((host.to_owned(), seconds.parse().ok()?)))
                .flatten()
        })
        .take(RECENT_KEPT)
        .collect()
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Puts `host` first in the recent list, used now.
pub(super) fn remember(host: &str) {
    let Some(file) = recent_file() else {
        return;
    };
    let mut recent = read_recent(&file);
    recent.retain(|(known, _)| known != host);
    recent.insert(0, (host.to_owned(), now_seconds()));
    recent.truncate(RECENT_KEPT);
    let text: String = recent
        .iter()
        .map(|(host, used)| format!("{used} {host}\n"))
        .collect();
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(&file, text);
}

/// The user's ssh config: `~/.ssh/config`.
fn ssh_config() -> String {
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(".ssh/config"))
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default()
}

/// What the field shows of the typed text: control characters as U+FFFD, so nothing is drawn as a control.
fn shown(typed: &str) -> String {
    typed
        .chars()
        .map(|c| if c.is_control() { '\u{fffd}' } else { c })
        .collect()
}

impl MainWindow {
    /// Opens the picker, centred near the top as the palette is. From the palette or the app menu, which close first
    /// and give the pane its keyboard back, so the picker opens after that, and the keyboard is its own.
    pub(super) fn open_host_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.defer_in(window, |this, window, cx| {
            this.open_host_picker_now(window, cx)
        });
    }

    fn open_host_picker_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.focused_pane(window, cx);
        let patterns = self.kit.record().faults().is("picker-pattern-hosts");
        self.host_picker = HostPicker {
            typed: String::new(),
            recent: recent_file()
                .map(|file| read_recent(&file))
                .unwrap_or_default(),
            config: config_hosts(&ssh_config(), patterns),
        };
        let area = self
            .kit
            .bounds_of(MAIN_SCREEN, super::command_palette::SEARCH_BOX_ID)
            .map_or_else(Area::default, Area::of);
        let opener = Opener {
            area,
            control: None,
            pane,
        };
        self.popover.open(
            SCREEN,
            opener,
            Placement::Centred {
                top: t::PALETTE_TOP,
            },
            window,
            cx,
        );
        self.popover.restart_list(self.host_rows().len());
        cx.notify();
    }

    fn host_rows(&self) -> Vec<Row> {
        let picker = &self.host_picker;
        rows(&picker.typed, &picker.recent, &picker.config, now_seconds())
    }

    /// Enter or a click on a row: a new window for the host. A refused name opens nothing (the planted fault
    /// `picker-passes-option` lets one through).
    fn pick_host(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.host_picker.typed.clone();
        let host = match self.host_rows().into_iter().nth(index) {
            Some(row) => row.host,
            None if self.kit.record().faults().is("picker-passes-option") && !typed.is_empty() => {
                typed
            }
            None => return,
        };
        self.close_popover(window, cx);
        self.open_remote_window(&host, cx);
    }

    /// A key while the picker holds the keyboard: the list's keys, Enter, typing, Backspace and Ctrl+V. True when
    /// it was taken.
    fn host_picker_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let stroke = &event.keystroke;
        if let Some(chord) = chord_of(stroke) {
            match self.popover.list_key(chord) {
                ListKey::Moved => {
                    cx.notify();
                    return true;
                }
                ListKey::Pick(index) => {
                    self.pick_host(index, window, cx);
                    return true;
                }
                ListKey::Ignored => {}
            }
        }
        let modifiers = &stroke.modifiers;
        if stroke.key == "enter" {
            // No row to pick (a refused name): nothing opens, unless a planted fault lets it through.
            self.pick_host(usize::MAX, window, cx);
            return true;
        }
        let changed = if modifiers.control && stroke.key == "v" {
            // Pasted as it is, control characters too, so the field can say why such a name is refused.
            match cx.read_from_clipboard().and_then(|item| item.text()) {
                Some(text) => {
                    self.host_picker.typed.push_str(text.trim_end_matches('\n'));
                    true
                }
                None => false,
            }
        } else if modifiers.control || modifiers.alt || modifiers.platform {
            return false;
        } else if stroke.key == "backspace" {
            self.host_picker.typed.pop().is_some()
        } else if let Some(text) = &stroke.key_char {
            self.host_picker.typed.push_str(text);
            true
        } else {
            false
        };
        if changed {
            self.popover.restart_list(self.host_rows().len());
            cx.notify();
        }
        changed
    }

    /// The open picker, drawn in the window's popover.
    pub(super) fn host_picker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let colors = self.colors.clone();
        let record = self.kit.record().clone();
        let found = self.host_rows();
        let typed = self.host_picker.typed.clone();
        let selected = self.popover.selected_row();
        let hair = t::hairline(window.scale_factor());
        let muted = paint(colors.muted_foreground, 1.0);
        let (text, ink) = if typed.is_empty() {
            (PLACEHOLDER.to_owned(), colors.muted_foreground)
        } else {
            (shown(&typed), colors.foreground)
        };
        let line = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(t::PALETTE_INPUT_HEIGHT - hair))
            .px(px(t::SPACE_16))
            .border_b(px(hair))
            .border_color(paint(colors.border, 1.0))
            .text_size(px(t::TEXT_TITLE))
            .text_color(paint(ink, 1.0))
            .child(text)
            .child(record.landmark_with_text("popover-input", 0, shown(&typed)));
        let mut list = div().flex().flex_col().p(px(t::POPOVER_PADDING));
        match refusal(&typed) {
            Some(why) => {
                list = list.child(
                    div()
                        .relative()
                        .px(px(t::SPACE_8))
                        .py(px(t::SPACE_6))
                        .text_size(px(t::TEXT_UI))
                        .text_color(paint(colors.err, 1.0))
                        .child(why)
                        .child(record.landmark_with_text("connect-field-error", 0, why.to_owned())),
                );
            }
            None => record.landmark_absent("connect-field-error", 0),
        }
        if found.is_empty() && refusal(&typed).is_none() {
            list = list.child(
                div()
                    .relative()
                    .px(px(t::SPACE_8))
                    .py(px(t::SPACE_6))
                    .text_size(px(t::TEXT_UI))
                    .text_color(muted)
                    .child(HINT)
                    .child(record.landmark_with_text("connect-hint", 0, HINT.to_owned())),
            );
        } else {
            record.landmark_absent("connect-hint", 0);
        }
        let mut section = "";
        for (index, row) in found.iter().enumerate() {
            if row.section != section && row.section != TYPED {
                section = row.section;
                list = list.child(
                    div()
                        .px(px(t::SPACE_8))
                        .pt(px(t::SPACE_6))
                        .text_size(px(t::TEXT_STATUS))
                        .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                        .text_color(muted)
                        .child(section),
                );
            }
            let this = cx.entity();
            let control =
                Control::new(Kind::ListRow, FIRST_ROW_ID + index as u32, row.host.clone())
                    .group(ROWS)
                    .detail(row.note.clone())
                    .checked(selected == Some(index))
                    .on_click(move |window, cx| {
                        this.update(cx, |this, cx| this.pick_host(index, window, cx))
                    });
            list = list.child(self.kit.build(SCREEN, control, window, cx));
        }
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .min_h(px(t::STATUS_HEIGHT - hair))
            .px(px(t::SPACE_12))
            .border_t(px(hair))
            .border_color(paint(colors.border, 1.0))
            .text_size(px(t::TEXT_STATUS))
            .text_color(muted)
            .child(FOOTER);
        let content = div()
            .flex()
            .flex_col()
            .w(px(t::PALETTE_WIDTH))
            .max_w(window.viewport_size().width - px(2.0 * t::POPOVER_WINDOW_MARGIN))
            .child(line)
            .child(list)
            .child(footer);
        let keys = cx.entity();
        let closer = cx.entity();
        self.popover.element(
            &self.kit,
            &self.colors,
            content.into_any_element(),
            move |event, window, cx| {
                keys.update(cx, |this, cx| {
                    if this.host_picker_key(event, window, cx) {
                        cx.stop_propagation();
                    }
                });
            },
            move |window, cx| closer.update(cx, |this, cx| this.close_popover(window, cx)),
            window,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_config_gives_its_plain_host_names() {
        let text = "Host gate gate-empty\n  HostName 127.0.0.1\nHost *.example\nhost=web? gate-locked\nHost !bad gate\n";
        assert_eq!(
            config_hosts(text, false),
            ["gate", "gate-empty", "gate-locked"]
        );
        assert_eq!(
            config_hosts(text, true),
            [
                "gate",
                "gate-empty",
                "*.example",
                "web?",
                "gate-locked",
                "!bad"
            ]
        );
    }

    #[test]
    fn refused_names_say_why_and_list_nothing() {
        assert_eq!(refusal("-oProxyCommand=sh"), Some(STARTS_WITH_DASH));
        assert_eq!(refusal("a b"), Some(SPACE_OR_CONTROL));
        assert_eq!(refusal("a\u{1}b"), Some(SPACE_OR_CONTROL));
        assert_eq!(refusal(""), None);
        assert!(rows("-x", &[], &["gate".into()], 0).is_empty());
    }

    #[test]
    fn typed_names_filter_and_come_first() {
        let config: Vec<String> = ["gate", "gate-locked"].map(String::from).to_vec();
        let recent = vec![("gate".to_owned(), 1000)];
        let found = rows("locked", &[], &config, 1000);
        assert_eq!(
            found
                .iter()
                .map(|row| (row.host.as_str(), row.note.as_str()))
                .collect::<Vec<_>>(),
            [
                ("locked", "as typed"),
                ("gate-locked", "From your ssh config")
            ]
        );
        let all = rows("", &recent, &config, 1000);
        assert_eq!(
            all.iter()
                .map(|row| (row.host.as_str(), row.note.as_str()))
                .collect::<Vec<_>>(),
            [("gate", "today"), ("gate-locked", "From your ssh config")]
        );
    }
}
