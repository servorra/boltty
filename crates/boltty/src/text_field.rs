//! The one-line text field every place of the window shares: it draws a [`LineField`], takes the mouse and the input
//! method, and moves text to and from the clipboard. A place puts it into a field control of the kit
//! ([`TextField::into_control`]), gives it the keys it has no use for itself ([`TextField::key`]) and is told when the
//! text changed.
//!
//! Planted faults: `field-caret-off-screen` never scrolls a long text to its caret, and `field-leaks-to-pane` sends what
//! a field takes to the pane as well.

use std::{cell::RefCell, ops::Range, rc::Rc};

use boltty_state::{
    field_paste::LINE,
    keys::{Chord, Key},
    line_field::{LineField, Outcome},
    themes::{Color, Colors},
};
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, ContentMask, DispatchPhase, FocusHandle, Hitbox, HitboxBehavior,
    InputHandler, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    Pixels, Point, ShapedText, SharedString, Styled, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, canvas, point,
    px, size,
};
use serde_json::{Map, Value, json};

use crate::{
    clipboard_text,
    control_look::paint,
    control_record::{ControlRecord, Faults, Part},
    controls::Control,
    main_window::chord_of,
    tokens as t, whole_text,
};

/// What a key or the mouse did to a field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Told {
    /// The text is another one now.
    Changed,
    /// Only the caret or the selection moved: there is something to draw, and nothing to search.
    Moved,
    /// A paste was refused, with the reason; the text is as it was.
    Refused(String),
}

/// How a place wants its field drawn.
pub(crate) struct Look {
    /// What a planted fault for one field calls it.
    pub name: &'static str,
    pub screen: &'static str,
    /// The field control's id on that screen; None for a field that is no control.
    pub id: Option<u32>,
    /// The landmark that carries what the record says of a field that is no control; None records nothing.
    pub landmark: Option<&'static str>,
    pub ink: Color,
    /// The selection's colour.
    pub selected: Color,
    /// The size of the text, the height of its line, and the caret's width and height, in logical px.
    pub text: f32,
    pub line: f32,
    pub caret: (f32, f32),
    /// Between the caret and the text's end, or the placeholder after it.
    pub gap: f32,
    /// What an empty field shows, and its colour.
    pub placeholder: Option<(SharedString, Color)>,
    /// A secret drawn as dots.
    pub hidden: bool,
    /// Whether the control record says dots, where that is not the same as what is drawn.
    pub record_hidden: Option<bool>,
    /// What has the keyboard while the field is typed in: its own handle, or its popover's.
    pub focuses: Vec<FocusHandle>,
    pub record: ControlRecord,
}

impl Look {
    /// A field as most places draw it, for the field `id` of `screen`, or for the landmark `popover-input`.
    pub fn new(
        name: &'static str,
        screen: &'static str,
        id: Option<u32>,
        colors: &Colors,
        record: &ControlRecord,
    ) -> Self {
        Self {
            name,
            screen,
            id,
            landmark: Some(INPUT_LANDMARK),
            ink: colors.foreground,
            selected: colors.accent,
            text: t::TEXT_UI,
            line: (t::TEXT_UI * LINE_HEIGHT).round(),
            caret: (t::CARET_WIDTH, t::CARET_HEIGHT),
            gap: 0.0,
            placeholder: None,
            hidden: false,
            record_hidden: None,
            focuses: Vec::new(),
            record: record.clone(),
        }
    }

    fn recorded_as_dots(&self) -> bool {
        self.record_hidden.unwrap_or(self.hidden)
    }

    /// The field is typed in while `focus` has the keyboard.
    #[must_use]
    pub fn typed_with(mut self, focus: Option<FocusHandle>) -> Self {
        self.focuses.extend(focus);
        self
    }
}

thread_local! {
    /// What the planted fault `field-leaks-to-pane` keeps for the pane.
    static LEAKED: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The planted fault `field-leaks-to-pane`: what a field took goes to the pane as well.
fn leak(text: &str) {
    if Faults::from_environment().is("field-leaks-to-pane") {
        LEAKED.with_borrow_mut(|leaked| leaked.push_str(text));
    }
}

/// What the fields leaked since the last frame, "" without the planted fault.
pub(crate) fn leaked() -> String {
    LEAKED.take()
}

/// The landmark that stands for a popover's input line.
const INPUT_LANDMARK: &str = "popover-input";

/// What a place does when the mouse or the input method did something; its keys it hears of from [`TextField::key`].
pub(crate) type Tell = Rc<dyn Fn(Told, &mut Window, &mut App)>;

/// All of a field's state that is drawn: a view kept from one frame to the next is drawn again when it differs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Seen {
    pub text: String,
    caret: usize,
    selection: Option<Range<usize>>,
    composing: String,
}

/// A field for a view that compares what it drew with what it would draw: equal while the field looks the same.
#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    pub field: TextField,
    pub seen: Seen,
}

impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        self.seen == other.seen
    }
}

/// A field's text and what the widget keeps of it. Clones are the same field.
#[derive(Clone)]
pub(crate) struct TextField(Rc<RefCell<Held>>);

struct Held {
    line: LineField,
    /// How far a text longer than the field is moved to the left.
    scroll: Pixels,
    /// The left button went down in the field and is still held.
    dragging: bool,
    drawn: Option<Drawn>,
    /// The field's own keyboard focus, once a place asked for it.
    focus: Option<FocusHandle>,
}

impl std::fmt::Debug for TextField {
    /// Never the text, which may be a secret.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextField").finish_non_exhaustive()
    }
}

impl Default for TextField {
    /// A name, a filter, a search or a path.
    fn default() -> Self {
        Self::new(LineField::new(LINE))
    }
}

/// The line as last painted, to find the letter under the pointer.
struct Drawn {
    shaped: ShapedText,
    /// Where the line's first letter is, or would be when it is scrolled out.
    start: Pixels,
    height: Pixels,
    places: Places,
    caret: Bounds<Pixels>,
}

/// Which byte of the drawn line stands for which byte of the text: a secret is drawn as dots, a control character as a
/// mark, and text being composed is drawn without being part of the text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Places(Vec<(usize, usize)>);

impl Places {
    fn text_at(&self, drawn: usize) -> usize {
        self.0.iter().rev().find(|(at, _)| *at <= drawn).map_or(0, |(_, text)| *text)
    }

    /// Where the letter at byte `text` starts in the drawn line; after what is being composed at the same place when
    /// `past` says so.
    fn drawn_at(&self, text: usize, past: bool) -> usize {
        let mut found = self.0.iter().filter(|(_, at)| *at == text).map(|(drawn, _)| *drawn);
        let first = found.next().unwrap_or(0);
        if past { found.next_back().unwrap_or(first) } else { first }
    }
}

/// The line to draw, which bytes of it stand for what, and the part being composed.
fn drawn_line(line: &LineField, hidden: bool) -> (String, Places, Range<usize>) {
    let caret = line.caret();
    let mut out = String::new();
    let mut places = Vec::new();
    let mut composed = 0..0;
    let add = |out: &mut String, c: char| {
        out.push(match c {
            _ if hidden => '\u{2022}',
            '\n' => '\u{23ce}',
            '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => '\u{fffd}',
            c => c,
        });
    };
    for (at, c) in line.text().char_indices().map(|(at, c)| (at, Some(c))).chain([(line.text().len(), None)]) {
        places.push((out.len(), at));
        if at == caret && !line.composing().is_empty() {
            composed.start = out.len();
            for c in line.composing().chars() {
                add(&mut out, c);
            }
            composed.end = out.len();
            places.push((out.len(), at));
        }
        if let Some(c) = c {
            add(&mut out, c);
        }
    }
    (out, Places(places), composed)
}

/// Bytes as the UTF-16 units input methods count in.
fn units(text: &str, bytes: usize) -> usize {
    text[..bytes].encode_utf16().count()
}

/// The byte `units` UTF-16 units into `text`.
fn byte_of(text: &str, units: usize) -> usize {
    let mut left = units;
    for (at, c) in text.char_indices() {
        if left < c.len_utf16() {
            return at;
        }
        left -= c.len_utf16();
    }
    text.len()
}

impl TextField {
    pub fn new(line: LineField) -> Self {
        Self(Rc::new(RefCell::new(Held { line, scroll: px(0.0), dragging: false, drawn: None, focus: None })))
    }

    pub fn text(&self) -> String {
        self.0.borrow().line.text().to_owned()
    }

    pub fn is_empty(&self) -> bool {
        self.0.borrow().line.is_empty()
    }

    /// Another text altogether, the caret at its end and nothing to undo.
    pub fn set(&self, text: &str) {
        self.0.borrow_mut().line.set(text);
    }

    pub fn select_all(&self) {
        self.0.borrow_mut().line.select_all();
    }

    /// Whether all of the text is selected; false for an empty field.
    pub fn all_selected(&self) -> bool {
        let held = self.0.borrow();
        held.line.selection().is_some_and(|range| range == (0..held.line.text().len()))
    }

    /// Nothing before now can be undone.
    pub fn forget(&self) {
        self.0.borrow_mut().line.forget();
    }

    pub fn seen(&self) -> Seen {
        let line = &self.0.borrow().line;
        Seen {
            text: line.text().to_owned(),
            caret: line.caret(),
            selection: line.selection(),
            composing: line.composing().to_owned(),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot { field: self.clone(), seen: self.seen() }
    }

    /// The field's own focus, which a click in it gives the keyboard to.
    pub fn focus(&self, cx: &App) -> FocusHandle {
        self.0.borrow_mut().focus.get_or_insert_with(|| cx.focus_handle()).clone()
    }

    /// What `event` does to the field; None when it is no key of a field. The place looks at its own keys first.
    pub fn key(&self, event: &KeyDownEvent, cx: &mut App) -> Option<Told> {
        let keystroke = &event.keystroke;
        let modifiers = &keystroke.modifiers;
        if modifiers.platform || modifiers.function {
            return None;
        }
        let typed = keystroke.key_char.as_deref().filter(|_| !modifiers.control && !modifiers.alt);
        self.act(chord_of(keystroke), typed, cx)
    }

    /// As [`TextField::key`], for a place that has the chord and the typed text apart.
    pub fn act(&self, chord: Option<Chord>, typed: Option<&str>, cx: &mut App) -> Option<Told> {
        let outcome = self.0.borrow_mut().line.key(chord, typed);
        if outcome != Outcome::Ignored {
            leak(typed.unwrap_or("\u{1b}[D"));
        }
        match outcome {
            Outcome::Ignored => None,
            Outcome::Kept => {
                // Only a key that selects makes a primary selection.
                let selects = chord.is_some_and(|chord| chord.mods.shift || chord.key == Key::Char('a'));
                if selects {
                    self.give_primary(cx);
                }
                Some(Told::Moved)
            }
            Outcome::Changed => Some(Told::Changed),
            Outcome::Copy(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                Some(Told::Moved)
            }
            Outcome::Cut(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                Some(Told::Changed)
            }
            Outcome::Paste => Some(self.paste(&clipboard_text::read(cx))),
        }
    }

    fn paste(&self, text: &str) -> Told {
        match self.0.borrow_mut().line.paste(text) {
            Ok(true) => Told::Changed,
            Ok(false) => Told::Moved,
            Err(why) => Told::Refused(why),
        }
    }

    fn give_primary(&self, cx: &mut App) {
        if let Some(text) = self.0.borrow().line.primary() {
            cx.write_to_primary(ClipboardItem::new_string(text.to_owned()));
        }
    }

    /// What the control record says of the field: its text, its caret and its selection, counted in characters.
    fn said(&self, hidden: bool) -> (String, Value, Value) {
        let held = self.0.borrow();
        let line = &held.line;
        let letters = |bytes: usize| line.text()[..bytes].chars().count();
        let text = if hidden { "\u{2022}".repeat(letters(line.text().len())) } else { line.text().to_owned() };
        let selection = line.selection().map(|range| [letters(range.start), letters(range.end)]);
        (text, json!(letters(line.caret())), json!(selection))
    }

    /// Puts the field into `control`: what it draws, and what the control record says of it.
    pub fn into_control(self, control: Control, look: Look, tell: Tell) -> Control {
        self.into_control_with(control, look, tell, |field| field)
    }

    /// As [`TextField::into_control`], with more in the control beside the field: `around` places it.
    pub fn into_control_with(
        self,
        control: Control,
        look: Look,
        tell: Tell,
        around: impl FnOnce(AnyElement) -> AnyElement,
    ) -> Control {
        let (text, caret, selection) = self.said(look.recorded_as_dots());
        control
            .field_text(text)
            .record_field("field_caret", caret)
            .record_field("field_selection", selection)
            .content(around(self.element(look, tell)))
    }

    /// The field for a place whose input line is no control; the look's landmark speaks of it in the record.
    pub fn into_line(self, look: Look, tell: Tell) -> AnyElement {
        if let Some(landmark) = look.landmark {
            let (text, caret, selection) = self.said(look.recorded_as_dots());
            let mut fields = Map::new();
            fields.insert("field_text".into(), json!(text));
            fields.insert("field_caret".into(), caret);
            fields.insert("field_selection".into(), selection);
            look.record.set_landmark_fields(landmark, 0, fields);
        }
        self.element(look, tell)
    }

    fn element(self, look: Look, tell: Tell) -> AnyElement {
        self.0.borrow_mut().line.set_name(look.name);
        let field = self.clone();
        let line = look.line;
        canvas(
            move |bounds, window, _| window.insert_hitbox(reach(bounds), HitboxBehavior::Normal),
            move |bounds, hitbox, window, cx| {
                field.paint(bounds, &look, window, cx);
                field.listen(&hitbox, &look.focuses, &tell, window);
                for focus in &look.focuses {
                    window.handle_input(focus, Typist { field: field.clone(), tell: tell.clone() }, cx);
                }
            },
        )
        // As high as a line of text, where the text element it stands for would be.
        .h(px(line))
        .w_full()
        .into_any_element()
    }

    fn paint(&self, bounds: Bounds<Pixels>, look: &Look, window: &mut Window, cx: &mut App) {
        let mut held = self.0.borrow_mut();
        let typing = look.focuses.iter().any(|focus| focus.is_focused(window));
        let (text, places, composed) = drawn_line(&held.line, look.hidden);
        let style = window.text_style();
        let run = |len: usize, underlined: bool| TextRun {
            len,
            color: paint(look.ink, 1.0),
            underline: underlined.then(|| UnderlineStyle {
                thickness: px(t::COMPOSED_UNDERLINE_WIDTH),
                color: None,
                wavy: false,
            }),
            ..style.to_run(len)
        };
        let runs: Vec<TextRun> = [(composed.start, false), (composed.len(), true), (text.len() - composed.end, false)]
            .into_iter()
            .filter(|(len, _)| *len > 0)
            .map(|(len, underlined)| run(len, underlined))
            .collect();
        let empty = text.is_empty();
        let shaped = window.text_system().shape_text(SharedString::from(text), px(look.text), &runs, None, None);
        let Ok(shaped) = shaped else { return };
        let height = bounds.size.height;
        let x_of = |byte: usize| shaped.visual_position_for_byte_index(byte, height).map_or(px(0.0), |at| at.x);
        let caret_at = x_of(places.drawn_at(held.line.caret(), true));
        let caret_width = px(look.caret.0);
        let gap = px(look.gap);
        // The part in sight: the caret while the field is typed in, else the text's start.
        let room = (bounds.size.width - caret_width - gap).max(px(0.0));
        let longest = (shaped.width() - room).max(px(0.0));
        held.scroll = if !typing || look.record.faults().is("field-caret-off-screen") {
            px(0.0)
        } else {
            held.scroll.max(caret_at - room).min(caret_at).min(longest).max(px(0.0))
        };
        let start = bounds.origin.x - held.scroll;
        // Only the field typed in shows its selection: a dialog has several.
        let selection = held.line.selection().filter(|_| typing && held.line.composing().is_empty());
        // On whole device pixels, off the letter before it.
        let scale = window.scale_factor();
        let middle = bounds.origin.y + (height - px(look.caret.1)) / 2.0;
        // The gap is kept after the last letter only: between two letters the caret stands where they meet.
        let after = if !empty && held.line.caret() == held.line.text().len() { gap } else { px(0.0) };
        let caret = Bounds::new(
            point(((start + caret_at) * scale).ceil() / scale + after, (middle * scale).ceil() / scale),
            size(caret_width, px(look.caret.1)),
        );
        window.with_content_mask(Some(ContentMask { bounds, fade_out: gpui::Edges::default() }), |window| {
            if let Some(range) = selection {
                let (from, to) = (x_of(places.drawn_at(range.start, false)), x_of(places.drawn_at(range.end, false)));
                let marked = Bounds::from_corners(
                    point(start + from.min(to), bounds.origin.y),
                    point(start + from.max(to), bounds.origin.y + height),
                );
                window.paint_quad(PaintQuad::new(marked).background(paint(look.selected, 1.0)));
            }
            // Too long for a field nobody types in: it ends in dots, as a label does.
            let cut = (!typing && !look.hidden && shaped.width() > bounds.size.width)
                .then(|| short(&held.line.text().replace('\n', "\u{23ce}"), bounds.size.width, look.text, look.ink, window))
                .flatten();
            let line = cut.as_ref().unwrap_or(&shaped);
            let _ = line.paint(point(start, bounds.origin.y), height, TextAlign::Left, None, window, cx);
            if let Some((words, ink)) = look.placeholder.clone().filter(|_| empty) {
                // The next letter goes before it, where the caret stands.
                let from = if typing { caret_width + gap } else { px(0.0) };
                if let Some(words) = short(&words, bounds.size.width - from, look.text, ink, window) {
                    let _ = words.paint(
                        point(bounds.origin.x + from, bounds.origin.y),
                        height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
            }
            if typing {
                window.paint_quad(PaintQuad::new(caret).background(paint(look.ink, 1.0)));
            }
        });
        if typing {
            match (look.id, look.landmark) {
                (Some(id), _) => {
                    look.record.measured_part(look.screen, id, Part::Named("field_caret_box"), caret, scale);
                }
                (None, Some(landmark)) => {
                    let x = (f32::from(caret.origin.x) * scale).round();
                    look.record.set_landmark_field(landmark, 0, "field_caret_x", json!(x));
                }
                (None, None) => {}
            }
        }
        held.drawn = Some(Drawn { shaped, start, height, places, caret });
    }

    /// The byte of the text nearest to `x`.
    fn letter_at(&self, x: Pixels) -> usize {
        let held = self.0.borrow();
        let Some(drawn) = &held.drawn else { return 0 };
        let at = point(x - drawn.start, drawn.height / 2.0);
        let found = drawn.shaped.closest_byte_index_for_pixel_point(at, drawn.height).unwrap_or_else(|edge| edge);
        drawn.places.text_at(found)
    }

    fn listen(&self, hitbox: &Hitbox, focuses: &[FocusHandle], tell: &Tell, window: &mut Window) {
        let (field, over, told) = (self.clone(), hitbox.clone(), tell.clone());
        let focuses = focuses.to_vec();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !over.is_hovered(window) {
                return;
            }
            let at = field.letter_at(event.position.x);
            match event.button {
                MouseButton::Left => {
                    {
                        let mut held = field.0.borrow_mut();
                        match event.click_count {
                            2 => held.line.select_word(at),
                            count if count >= 3 => held.line.select_all(),
                            _ => held.line.place(at, event.modifiers.shift),
                        }
                        // A word or the whole line stays selected as the pointer trembles.
                        held.dragging = event.click_count < 2;
                    }
                    field.give_primary(cx);
                    told(Told::Moved, window, cx);
                }
                MouseButton::Middle => {
                    // Never the pane's behind the field.
                    cx.stop_propagation();
                    // What is pasted into is typed in next, as after a click with the left button.
                    if let Some(focus) = focuses.first()
                        && !focuses.iter().any(|focus| focus.is_focused(window))
                    {
                        window.focus(focus, cx);
                    }
                    let text = cx.read_from_primary().and_then(|item| item.text()).unwrap_or_default();
                    leak(&text);
                    field.0.borrow_mut().line.place(at, false);
                    let outcome = field.paste(&text);
                    told(outcome, window, cx);
                }
                _ => {}
            }
        });
        let (field, told) = (self.clone(), tell.clone());
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || !field.0.borrow().dragging {
                return;
            }
            if event.pressed_button != Some(MouseButton::Left) {
                field.0.borrow_mut().dragging = false;
                return;
            }
            let at = field.letter_at(event.position.x);
            if field.0.borrow().line.caret() != at {
                field.0.borrow_mut().line.place(at, true);
                told(Told::Moved, window, cx);
            }
        });
        let field = self.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture && std::mem::take(&mut field.0.borrow_mut().dragging) {
                field.give_primary(cx);
            }
        });
    }
}

/// `text` on one line at most `width` wide, its end replaced by dots when it is longer.
fn short(text: &str, width: Pixels, size: f32, ink: Color, window: &Window) -> Option<ShapedText> {
    let style = window.text_style();
    let shape = |text: String| {
        let run = TextRun { color: paint(ink, 1.0), ..style.to_run(text.len()) };
        window.text_system().shape_text(SharedString::from(text), px(size), &[run], None, None).ok()
    };
    let whole = shape(text.to_owned())?;
    if whole.width() <= width {
        return Some(whole);
    }
    let room = width - shape("\u{2026}".to_owned())?.width();
    let fits = |end: usize| whole.visual_position_for_byte_index(end, px(size)).is_some_and(|at| at.x <= room);
    let end = text.char_indices().map(|(at, _)| at).take_while(|at| fits(*at)).last().unwrap_or(0);
    shape(format!("{}\u{2026}", text[..end].trim_end()))
}

/// The interface's line height, as gpui's text elements draw it.
pub(crate) const LINE_HEIGHT: f32 = std::f32::consts::GOLDEN_RATIO;

/// Where a press counts as one in the field: the padding around the text too.
fn reach(bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    bounds.extend(gpui::Edges { top: px(t::SPACE_6), bottom: px(t::SPACE_6), left: px(t::SPACE_8), right: px(t::SPACE_8) })
}

/// The field's side of an input method.
struct Typist {
    field: TextField,
    tell: Tell,
}

impl InputHandler for Typist {
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        if whole_text::is_echo(text) {
            return;
        }
        let told = {
            let mut held = self.field.0.borrow_mut();
            let line = &mut held.line;
            if text.is_empty() || !line.composing().is_empty() {
                // The end of composing: what was composed goes, whatever comes for it.
                line.compose("");
            } else if let Some(range) = range.filter(|_| !line.is_secret()) {
                let (from, to) = (byte_of(line.text(), range.start), byte_of(line.text(), range.end));
                line.place(from, false);
                line.place(to, true);
            }
            if line.insert(text) { Told::Changed } else { Told::Moved }
        };
        (self.tell)(told, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.field.0.borrow_mut().line.compose(text);
        (self.tell)(Told::Moved, window, cx);
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        self.field.0.borrow_mut().line.compose("");
        (self.tell)(Told::Moved, window, cx);
    }

    fn marked_text_range(&mut self, _: &mut Window, _: &mut App) -> Option<Range<usize>> {
        let held = self.field.0.borrow();
        let line = &held.line;
        let length = line.composing().encode_utf16().count();
        let start = if line.is_secret() { 0 } else { units(line.text(), line.caret()) };
        (length > 0).then_some(start..start + length)
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut App) -> Option<UTF16Selection> {
        let held = self.field.0.borrow();
        let line = &held.line;
        let range = match line.selection() {
            _ if line.is_secret() => 0..0,
            Some(range) => units(line.text(), range.start)..units(line.text(), range.end),
            None => {
                let caret = units(line.text(), line.caret());
                caret..caret
            }
        };
        Some(UTF16Selection { range, reversed: false })
    }

    /// Never a secret's text.
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<String> {
        let held = self.field.0.borrow();
        let text = (!held.line.is_secret()).then_some(held.line.text())?;
        Some(text[byte_of(text, range.start)..byte_of(text, range.end)].to_owned())
    }

    fn bounds_for_range(&mut self, _: Range<usize>, _: &mut Window, _: &mut App) -> Option<Bounds<Pixels>> {
        self.field.0.borrow().drawn.as_ref().map(|drawn| drawn.caret)
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut App) -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boltty_state::field_paste::{LINE, SECRET};

    #[test]
    fn the_drawn_line_leads_back_to_the_text() {
        let mut line = LineField::new(LINE);
        line.set("a\u{e9}\u{1}b");
        let (text, places, _) = drawn_line(&line, false);
        assert_eq!(text, "a\u{e9}\u{fffd}b");
        // The mark is three bytes for one.
        assert_eq!((places.text_at(0), places.text_at(3), places.text_at(6), places.text_at(7)), (0, 3, 4, 5));
        assert_eq!(places.drawn_at(4, false), 6);
    }

    #[test]
    fn composed_text_is_drawn_at_the_caret() {
        let mut line = LineField::new(LINE);
        line.set("ab");
        line.place(1, false);
        line.compose("xy");
        let (text, places, composed) = drawn_line(&line, false);
        assert_eq!((text.as_str(), composed), ("axyb", 1..3));
        assert_eq!((places.drawn_at(1, false), places.drawn_at(1, true)), (1, 3));
        assert_eq!((places.text_at(2), places.text_at(3), places.text_at(4)), (1, 1, 2));
    }

    #[test]
    fn a_hidden_secret_is_drawn_as_dots() {
        let mut line = LineField::new(SECRET).secret();
        line.set("k\u{e9}y");
        line.compose("z");
        let (text, places, _) = drawn_line(&line, true);
        assert_eq!(text, "\u{2022}".repeat(4));
        assert_eq!(places.text_at(6), 3);
    }

    #[test]
    fn input_methods_count_in_utf16() {
        let text = "a\u{1f44d}\u{e9}";
        assert_eq!((units(text, 5), units(text, 7)), (3, 4));
        assert_eq!((byte_of(text, 3), byte_of(text, 4), byte_of(text, 9)), (5, 7, 7));
    }
}
