//! The side tabs as a view of their own, drawn through gpui's view cache: a frame reuses the rows' last layout and
//! paint unless something they show has changed, so a key typed into a pane does not lay out every tab again.
//!
//! The window decides in its own render what the rows show (their data, read from the panes there, so the rows'
//! build reads no pane) and hashes it into the view's cache key. The view's render builds the rows from the window
//! (`MainWindow::side_column_drawn`), so a notified window draws them again too. What the build leaves for later frames
//! (the keyboard's stops and groups, the record's lines) is kept by the kit and the record for frames that reuse it.

use gpui::{Context, IntoElement, ParentElement, Render, Styled, WeakEntity, Window, div};

use super::MainWindow;

/// The view's name in the kit and the record.
pub(super) const SLOT: &str = "side-tabs";

/// The side tabs' view: it draws what the window builds for it.
pub(super) struct SideView {
    pub(super) main: WeakEntity<MainWindow>,
}

impl Render for SideView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let column = self
            .main
            .update(cx, |main, cx| main.side_column_drawn(window, cx));
        div().size_full().flex().children(column.ok())
    }
}

/// Whether the cache check is on (`BOLTTY_CACHE_CHECK`, for the gates): every frame draws the rows, and one that would
/// have reused them checks that it drew what they kept.
pub(super) fn cache_check() -> bool {
    static CHECK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CHECK.get_or_init(|| std::env::var_os("BOLTTY_CACHE_CHECK").is_some_and(|value| value == "1"))
}

/// Feeds what a value prints into a hasher, without building the text.
pub(super) struct HashWriter<'a, H: std::hash::Hasher>(pub(super) &'a mut H);

impl<H: std::hash::Hasher> std::fmt::Write for HashWriter<'_, H> {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0.write(text.as_bytes());
        Ok(())
    }
}
