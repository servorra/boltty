//! The side tabs as cached views of their own, drawn through gpui's view cache: an idle frame reuses the whole
//! column without reading panes or formatting keys, and a frame where one row, hover target or working badge changes
//! rebuilds only the affected project section and item views rather than every row or the whole tree-lines layer.
//!
//! [`SideView`] holds the column head ([`SideItemView`]) and one [`SideSectionView`] per visible project section
//! (off-screen sections take a spacer of the exact height). Each [`SideSectionView`] holds its own [`SideItemView`]s
//! (header, tab rows, split pane rows) and its own cached [`SideLinesView`]. What each build leaves for later frames
//! (the keyboard's stops and groups, the record's lines) is kept by the kit and the record per slot.

use std::borrow::Cow;

use gpui::{Context, IntoElement, Render, WeakEntity, Window};

use super::MainWindow;

/// The outer view's name in the kit and the record.
pub(super) const SLOT: &str = "side-tabs";

/// Identifies one cached item inside the side column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum ItemId {
    Head,
    Group(u32),
    Tab(usize),
    Pane(u32),
}

impl ItemId {
    pub(super) fn slot_name(self) -> Cow<'static, str> {
        match self {
            ItemId::Head => Cow::Borrowed("side-head"),
            ItemId::Group(index) => Cow::Owned(format!("side-group:{index}")),
            ItemId::Tab(tab) => Cow::Owned(format!("side-row:{tab}")),
            ItemId::Pane(place) => Cow::Owned(format!("side-pane:{place}")),
        }
    }
}

/// Identifies one project section view inside the side list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct SectionId(pub(super) usize);

impl SectionId {
    pub(super) fn slot_name(self) -> Cow<'static, str> {
        Cow::Owned(format!("side-sec:{}", self.0))
    }

    pub(super) fn lines_slot_name(self) -> Cow<'static, str> {
        Cow::Owned(format!("side-lines:{}", self.0))
    }
}

/// The side tabs' outer view: it draws the column shell and its cached section views.
pub(super) struct SideView {
    pub(super) main: WeakEntity<MainWindow>,
}

impl Render for SideView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.main
            .update(cx, |main, cx| main.side_column_drawn(window, cx))
            .unwrap_or_else(|_| gpui::Empty.into_any_element())
    }
}

/// One cached project section inside the side list, holding its item views and its tree-lines view.
pub(super) struct SideSectionView {
    pub(super) main: WeakEntity<MainWindow>,
    pub(super) id: SectionId,
}

impl Render for SideSectionView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.main
            .update(cx, |main, cx| main.side_section_drawn(self.id, window, cx))
            .unwrap_or_else(|_| gpui::Empty.into_any_element())
    }
}

/// One cached item inside the side column (head, project header, tab row, or pane row).
pub(super) struct SideItemView {
    pub(super) main: WeakEntity<MainWindow>,
    pub(super) id: ItemId,
}

impl Render for SideItemView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.main
            .update(cx, |main, cx| main.side_item_drawn(self.id, window, cx))
            .unwrap_or_else(|_| gpui::Empty.into_any_element())
    }
}

/// One cached tree-lines layer for a project section, rebuilt only when layout, style, colours, or trace route move.
pub(super) struct SideLinesView {
    pub(super) main: WeakEntity<MainWindow>,
    pub(super) id: SectionId,
}

impl Render for SideLinesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.main
            .update(cx, |main, cx| main.side_lines_drawn(self.id, window, cx))
            .unwrap_or_else(|_| gpui::Empty.into_any_element())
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
