//! Text an input method hands over whole (Chinese, an emoji picker) for the window's own fields. A pane and the code
//! editor take such text through an input handler of their own; a field reads key presses only, so without this the
//! text is lost. A handler at the window's root passes it on as key presses, one for each character, to whatever has
//! the keyboard.

use std::{cell::RefCell, ops::Range};

use gpui::{
    AnyElement, App, Bounds, InputHandler, IntoElement, KeyDownEvent, Keystroke, Modifiers, Pixels, Point, Styled,
    UTF16Selection, Window, canvas, px,
};

use crate::control_record::Faults;

thread_local! {
    /// What the last key press nobody took types: the platform offers that text to the input handler too, and it was
    /// already passed over once.
    static UNTAKEN: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// For the root's `on_key_down`: a key press that reached it was taken by nobody.
pub(crate) fn key_untaken(event: &KeyDownEvent) {
    let modifiers = &event.keystroke.modifiers;
    let offered = !(modifiers.control || modifiers.alt || modifiers.platform || modifiers.function);
    UNTAKEN.set(event.keystroke.key_char.clone().filter(|_| offered));
}

/// Whether `text`, offered to an input handler, is only the key press nobody took, offered once more.
pub(crate) fn is_echo(text: &str) -> bool {
    UNTAKEN.take().is_some_and(|untaken| untaken == text)
}

/// The root's handler. Place it as the root's first child: a pane or an editor paints later, and the handler painted
/// last is the one in use. The planted fault `whole-text-lost` leaves it out.
pub(crate) fn handler() -> AnyElement {
    canvas(
        |_, _, _| (),
        |_, (), window, cx| {
            if let Some(focus) = window.focused(cx)
                && !Faults::from_environment().is("whole-text-lost")
            {
                window.handle_input(&focus, Typist, cx);
            }
        },
    )
    .absolute()
    .size(px(0.0))
    .into_any_element()
}

struct Typist;

impl InputHandler for Typist {
    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, window: &mut Window, cx: &mut App) {
        if is_echo(text) {
            return;
        }
        // A line break would be Enter, and other control characters other keys: none of them is text of a field.
        for c in text.chars().filter(|c| !c.is_control()) {
            let key = if c == ' ' { "space".to_owned() } else { c.to_string() };
            window.dispatch_keystroke(
                Keystroke { modifiers: Modifiers::default(), key, key_char: Some(c.to_string()) },
                cx,
            );
        }
        // The characters nobody took are not the platform's to offer again.
        UNTAKEN.take();
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut App) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: 0..0, reversed: false })
    }

    // Text still being composed is not shown: the field learns of it once it is finished.
    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        _: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn marked_text_range(&mut self, _: &mut Window, _: &mut App) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut App) {}

    /// Never what a field holds: it may be a secret.
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<String> {
        None
    }

    fn bounds_for_range(&mut self, _: Range<usize>, _: &mut Window, _: &mut App) -> Option<Bounds<Pixels>> {
        None
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut App) -> Option<usize> {
        None
    }
}
