//! The tabs in the title bar, drawn from gpui's view cache: a frame in which no tab changed reuses the whole strip
//! instead of laying out every tab again.
//!
//! A tab is as wide as its title, and a cached view needs its size before it is drawn. So a strip whose key is new is
//! drawn as an ordinary part of the title bar, which measures it; the next frame with the same key gives the view that
//! size and gpui keeps what it draws. Both ways use the same view, so what its elements keep between frames (a press
//! waiting for its release) stays with them.
//!
//! The key ([`MainWindow::top_tabs_key`]) holds everything a tab shows or its clicks use. What it cannot foresee, a
//! hover fade on its way and the rename field with its caret, is drawn anew in every frame.

use std::{
    cell::Cell,
    collections::hash_map::DefaultHasher,
    hash::{Hash as _, Hasher as _},
    rc::Rc,
};

use gpui::{
    AnyElement, AnyView, App, AppContext as _, Bounds, Context, Entity, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, MouseUpEvent, ParentElement as _, Pixels, Render,
    StyleRefinement, Styled as _, WeakEntity, Window, canvas, div, px,
};

use super::{
    FIRST_TAB_ID, MainWindow, SCREEN, close_guard, side_view, tab_field_width,
    tab_rename::FIELD_ID as RENAME_FIELD_ID,
};
use crate::{
    controls::{Control, Kind, interface_font},
    icons::Icon,
    tokens as t,
};

/// The view's name in the kit and the record.
const SLOT: &str = "top-tabs";

/// The strip's view: its content is the window's, which holds what the tabs show.
struct TopTabsView {
    main: WeakEntity<MainWindow>,
}

impl Render for TopTabsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.main
            .update(cx, |main, cx| main.top_tabs_drawn(window, cx))
            .unwrap_or_else(|_| gpui::Empty.into_any_element())
    }
}

/// A strip's key and the box it was laid out in.
type Laid = (u64, Bounds<Pixels>);

/// What the window keeps of the strip between frames.
pub(super) struct TopTabs {
    view: Entity<TopTabsView>,
    /// The key and the box the strip was last laid out with.
    laid: Rc<Cell<Option<Laid>>>,
    /// The key the last frame gave the cached view; None when it drew the strip as a part of the title bar.
    kept: Cell<Option<u64>>,
    /// Counts the changes of hover and press on the tabs' controls.
    touched: Rc<Cell<u64>>,
    /// A hover fade was on its way when the strip was last built.
    moving: Cell<bool>,
    /// How many tabs the last frame had, so what the controls of closed ones kept can go.
    tabs: Cell<usize>,
    /// Counts frames, for a key that never repeats under the cache check.
    frames: Cell<u64>,
}

impl TopTabs {
    pub(super) fn new(cx: &mut Context<MainWindow>) -> Self {
        let main = cx.weak_entity();
        Self {
            view: cx.new(|_| TopTabsView { main }),
            laid: Rc::default(),
            kept: Cell::default(),
            touched: Rc::default(),
            moving: Cell::default(),
            tabs: Cell::default(),
            frames: Cell::default(),
        }
    }
}

/// The control ids of tabs `from` to `to`: two for each, the tab's and its close button's.
fn control_ids(from: usize, to: usize) -> std::ops::Range<u32> {
    FIRST_TAB_ID + 2 * from as u32..FIRST_TAB_ID + 2 * to as u32
}

impl MainWindow {
    /// The tabs of the title bar, from the cache when none of them changed; None without a tab.
    pub(super) fn top_tabs(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let top = &self.top_tabs;
        let tabs = self.workspace.groups.len();
        self.forget_top_tabs_from(tabs);
        if tabs == 0 {
            return None;
        }
        let record = self.kit.record();
        let key = self.top_tabs_key(window, cx);
        let laid = top.laid.get().filter(|(of, _)| *of == key);
        // The planted `top-tabs-uncached` lays every tab out in every frame, as before the cache.
        let anew = top.moving.get()
            || self.renaming().is_some()
            || record.faults().is("top-tabs-uncached");
        let height = px(t::TITLE_BAR_HEIGHT);
        let view = top.view.clone();
        let mut same = false;
        let strip = match laid.filter(|_| !anew) {
            Some((_, bounds)) => {
                let mut given = key;
                if side_view::cache_check() {
                    top.frames.set(top.frames.get().wrapping_add(1));
                    given ^= top.frames.get().rotate_left(32);
                    same = top.kept.get() == Some(key)
                        && !window.is_refreshing()
                        && !window.is_view_dirty(view.entity_id());
                }
                top.kept.set(Some(key));
                let mut style = StyleRefinement::default();
                style.size.width = Some(bounds.size.width.into());
                style.size.height = Some(height.into());
                style.flex_shrink = Some(0.0);
                AnyView::from(view)
                    .cached(style)
                    .cache_key(given)
                    .into_any_element()
            }
            None => {
                top.kept.set(None);
                view.into_any_element()
            }
        };
        self.kit.slot_present(SLOT);
        if self.renaming().is_none() {
            self.kit
                .forget_slot_controls(SCREEN, RENAME_FIELD_ID..RENAME_FIELD_ID + 1);
        }
        let store = Rc::clone(&top.laid);
        let checked = record.clone();
        // First in the box, so it has measured the strip before the strip itself is placed.
        let measure = canvas(
            move |bounds, _, _| {
                let before = store.replace(Some((key, bounds)));
                // A strip that moved is drawn again whatever its key says, so only one in its old place is compared.
                if same && before == Some((key, bounds)) {
                    checked.slot_expect_same(SLOT);
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        Some(
            div()
                .relative()
                .flex()
                .flex_none()
                .h(height)
                .child(measure)
                .child(record.slot_marker(SLOT))
                .child(strip)
                .into_any_element(),
        )
    }

    /// The title bar has only its first `tabs` tabs now: where the others were and what their controls kept (a pointer
    /// over one that closed) is forgotten, so a tab that takes such a place later starts at rest.
    pub(super) fn forget_top_tabs_from(&self, tabs: usize) {
        let before = self.top_tabs.tabs.replace(tabs);
        if tabs < before {
            self.places.keep_tabs(tabs);
            self.kit
                .forget_slot_controls(SCREEN, control_ids(tabs, before));
        }
    }

    /// Everything the tabs show and their clicks use, as one number.
    fn top_tabs_key(&self, window: &Window, cx: &App) -> u64 {
        // The planted `tab-key-misses-state` leaves out the tabs' titles and states.
        let misses_state = self.kit.record().faults().is("tab-key-misses-state");
        let mut key = DefaultHasher::new();
        self.workspace.active.hash(&mut key);
        self.workspace.groups.len().hash(&mut key);
        for (index, group) in self.workspace.groups.iter().enumerate() {
            // The close button closes these panes.
            group.layout.leaves().hash(&mut key);
            if !misses_state {
                self.tab_title(index).hash(&mut key);
                self.tab_state(index, cx).hash(&mut key);
            }
        }
        self.renaming().hash(&mut key);
        // The controls' states: hover and press, and the keyboard's place with whether a key was the last input.
        self.top_tabs.touched.get().hash(&mut key);
        let ids = control_ids(0, self.workspace.groups.len());
        self.kit.slot_focus(SCREEN, ids, window, cx).hash(&mut key);
        window.last_input_was_keyboard().hash(&mut key);
        // The look all tabs share.
        self.colors_rev.hash(&mut key);
        interface_font().hash(&mut key);
        (t::corners().step as u8).hash(&mut key);
        window.scale_factor().to_bits().hash(&mut key);
        self.live.opacity.to_bits().hash(&mut key);
        // Whether a hover fades in.
        self.kit.motion().hash(&mut key);
        window.is_window_active().hash(&mut key);
        key.finish()
    }

    /// The strip's content, built when the title bar draws it anew or the cached view misses.
    fn top_tabs_drawn(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let record = self.kit.record().clone();
        record.slot_begin(SLOT);
        let touched = Rc::clone(&self.top_tabs.touched);
        let main = cx.weak_entity();
        self.kit.slot_begin_with_notify(
            SLOT,
            Rc::new(move |cx: &mut App| {
                touched.set(touched.get().wrapping_add(1));
                let _ = main.update(cx, |_, cx| cx.notify());
            }),
        );
        let moves = crate::motion::moves();
        // As tall as the title bar, so the tabs are centred from the same whole pixel whether or not they are cached.
        let mut strip = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(t::SPACE_6))
            .h(px(t::TITLE_BAR_HEIGHT));
        for index in 0..self.workspace.groups.len() {
            strip = strip.child(self.top_tab(index, window, cx));
        }
        let moving = crate::motion::moves() != moves;
        self.top_tabs.moving.set(moving);
        // A fade asks for the next frame in the name of this view; the window has to draw it.
        if moving && !crate::motion::test_clock() {
            let main = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                let _ = main.update(cx, |_, cx| cx.notify());
            });
        }
        self.kit.slot_end();
        record.slot_end(SLOT);
        div()
            .flex()
            .flex_none()
            .child(record.slot_paint_edge(SLOT, true))
            .child(strip)
            .child(record.slot_paint_edge(SLOT, false))
            .into_any_element()
    }

    /// Tab `index` with its close button, in the box that starts its drag and measures where it is.
    fn top_tab(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let label = self.tab_title(index);
        let id = FIRST_TAB_ID + 2 * index as u32;
        let leaves = self.workspace.groups[index].layout.leaves();
        let closer = this.clone();
        // Inside the tab: its press is its own, and an inactive tab keeps the close's room but Tab skips it.
        let close = Control::new(Kind::IconButtonInline, id + 1, format!("Close {label}"))
            .icon(Icon::Close)
            .inside(index == self.workspace.active)
            .on_click(move |window, cx| {
                // The tab under the button must not take this click as its own.
                cx.stop_propagation();
                let leaves = leaves.clone();
                closer.update(cx, |this, cx| {
                    this.act(window, cx, move |this, window, cx| {
                        this.request_close(leaves, close_guard::Route::TitleTab, window, cx)
                    });
                });
            });
        let mut tab = Control::new(Kind::Tab, id, label)
            .checked(index == self.workspace.active)
            .trailing(self.kit.build(SCREEN, close, window, cx));
        // The state dot's place is kept on every tab, so a dot that comes or goes never moves a tab (the planted
        // fault `tab-dot-shifts` takes the room only while a dot shows, as before).
        match self.tab_dot(index, cx) {
            Some(dot) => tab = tab.leading(dot),
            None if !self.kit.record().faults().tab_dot_shifts() => {
                tab = tab.leading(div().flex_none().size(px(t::TAB_DOT_SIZE)));
            }
            None => {}
        }
        let tab = tab.on_click(move |window, cx| {
            this.update(cx, |this, cx| {
                this.act(window, cx, move |this, _, _| this.select_tab(index));
            });
        });
        // While this tab is being renamed its field takes the tab's place.
        let renamed = if self.renaming() == Some(index) {
            self.rename_field(tab_field_width(), window, cx)
        } else {
            None
        };
        let released = cx.listener(move |this, event: &MouseUpEvent, window, cx| {
            if event.button == MouseButton::Left
                && this.title_released(index, event.click_count, event.position, window, cx)
            {
                cx.stop_propagation();
            }
        });
        let menu = cx.listener(move |this, event: &MouseDownEvent, window, cx| {
            this.open_tab_menu(index, event.position, window, cx);
        });
        div()
            .relative()
            .flex_none()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.press_tab(index, event.position, cx);
                }),
            )
            .on_mouse_down(MouseButton::Right, menu)
            .on_mouse_up(MouseButton::Left, released)
            .child(match renamed {
                Some(field) => field,
                None => self.kit.build(SCREEN, tab, window, cx),
            })
            .child(self.places.tab(index))
            .into_any_element()
    }
}
