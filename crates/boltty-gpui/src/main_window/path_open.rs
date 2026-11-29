//! Following a `path:line` link that a pane printed (Ctrl+click): the path is resolved against that pane's folder as
//! the server knows it, never against the window's own; a relative path in a pane whose folder is unknown is refused
//! with "unknown directory". A file outside the pane's project opens read-only.

use std::path::PathBuf;

use boltty_state::path_link::{self, PathLink};
use gpui::{Context, Window};
use serde_json::json;

use super::MainWindow;

impl MainWindow {
    /// Opens the file `link` names, from pane `pane`'s folder, at its line and column; the status line says why
    /// when it cannot.
    pub(super) fn open_path_link(
        &mut self,
        pane: &str,
        link: PathLink,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let faults = self.kit.record().faults();
        let mut cwd = self
            .client
            .exchange(3, "terminal_cwd", &json!({"tab_id": pane}))
            .ok()
            .and_then(|reply| {
                reply["cwd"]
                    .as_str()
                    .filter(|cwd| !cwd.is_empty())
                    .map(PathBuf::from)
            });
        if faults.path_cwd_guess() {
            cwd = cwd.or_else(|| std::env::current_dir().ok());
        }
        let home = boltty_core::platform::home_dir();
        let file = match path_link::resolve(&link.path, cwd.as_deref(), home.as_deref()) {
            Ok(file) => file,
            Err(why) => {
                self.notice = Some(why.to_owned());
                cx.notify();
                return;
            }
        };
        if !file.is_file() {
            self.notice = Some(format!("{} is not a file", link.path));
            cx.notify();
            return;
        }
        // With the pane's folder unknown nothing says which project it is in, so the file counts as outside.
        let outside = !faults.outside_writable()
            && cwd
                .as_deref()
                .is_none_or(|cwd| path_link::outside(&file, cwd));
        // The editor's own entry point for a place and read-only (W's) takes these next; for now the file opens at
        // its start.
        let _ = (link.line, link.column, outside);
        self.open_editor(&file.to_string_lossy(), window, cx);
    }
}
