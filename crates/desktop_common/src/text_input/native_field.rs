//! The platform's own text fields over the painted ones. A phone's browser gives its keyboard,
//! edit menu, magnifier and dictation only to a real field that a finger touched, so the web app
//! keeps one over every visible [`TextInput`] through a [`NativeFieldHost`]. The input stays the
//! owner of the text, the selection and undo. While a real field has the keyboard it draws the
//! text and the caret, and the painted input leaves them out.
//!
//! Without a host, as in the desktop app, nothing here has an effect.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyWindowHandle, App, Bounds, Context, Entity, FontWeight, Global, Hitbox, Hsla, KeyDownEvent, Keystroke,
    Pixels, PlatformInput, Point, SharedString, WeakEntity, Window, point,
};

use super::{Mode, TextInput};

pub type FieldId = u64;

const COVER_ACROSS: [f32; 3] = [0.1, 0.5, 0.9];
const COVER_DOWN: [f32; 5] = [0.05, 0.25, 0.5, 0.75, 0.95];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    SingleLine,
    MultiLine,
    Password,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FieldStyle {
    pub font_family: SharedString,
    pub font_size: Pixels,
    pub font_weight: FontWeight,
    pub line_height: Pixels,
    pub text: Hsla,
    pub placeholder: Hsla,
    pub caret: Hsla,
}

/// A field's text and the selection in it, in UTF-16 code units.
#[derive(Clone, PartialEq)]
pub struct FieldText {
    pub text: SharedString,
    pub selection: Range<usize>,
}

/// A text input in the frame that was just drawn.
pub struct NativeField {
    pub id: FieldId,
    pub kind: FieldKind,
    /// Where the text is, in window coordinates.
    pub bounds: Bounds<Pixels>,
    /// The part of `bounds` that nothing clips.
    pub visible: Bounds<Pixels>,
    pub style: FieldStyle,
    pub placeholder: SharedString,
    pub read_only: bool,
    /// Whether the app wants the keyboard to be in this field.
    pub focused: bool,
    /// Whether the painted text is where the real field would draw it. Rendered Markdown isn't, so
    /// there the input finds the place for the caret.
    pub looks_native: bool,
    /// Whether something covers a part of it. The real field lies above everything Fern draws, so
    /// the painted text has to show then.
    pub partly_covered: bool,
    /// What to write into the real field, when that differs from what it is known to hold.
    pub write: Option<FieldText>,
}

/// The real field that has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Active {
    pub id: FieldId,
    /// How tall its text is, once known. Its lines can break elsewhere than the painted ones.
    pub text_height: Option<Pixels>,
}

pub trait NativeFieldHost {
    /// Puts real fields where `fields` are, removes all others, and returns the one with the keyboard.
    fn show(&self, fields: &[NativeField]) -> Option<Active>;

    /// Changes what the real field holds, without waiting for the next frame.
    fn write(&self, id: FieldId, text: &FieldText);
}

pub enum FieldEvent {
    Focused,
    Blurred,
    /// The user changed the text or the selection. A composition is not final yet.
    Edited { text: String, selection: Range<usize>, composing: bool },
}

pub(super) struct PaintedField {
    pub(super) input: Entity<TextInput>,
    pub(super) hitbox: Hitbox,
    pub(super) field: NativeField,
}

struct Placed {
    input: WeakEntity<TextInput>,
    window: AnyWindowHandle,
    kind: FieldKind,
    holds: FieldText,
}

struct NativeFields {
    host: Rc<dyn NativeFieldHost>,
    painted: Vec<PaintedField>,
    /// A tap can draw a frame and leave another to draw before the fields are placed.
    is_placing: bool,
    placed: HashMap<FieldId, Placed>,
    active: Option<Active>,
    active_input: Option<WeakEntity<TextInput>>,
}

impl Global for NativeFields {}

pub fn install(host: Rc<dyn NativeFieldHost>, cx: &mut App) {
    cx.set_global(NativeFields { host, painted: Vec::new(), is_placing: false, placed: HashMap::new(), active: None, active_input: None });
}

pub(crate) fn enabled(cx: &App) -> bool {
    cx.has_global::<NativeFields>()
}

/// Called as a window is drawn, before its elements.
pub(crate) fn begin_frame(window: &Window, cx: &mut App) {
    if !enabled(cx) {
        return;
    }
    let fields = cx.global_mut::<NativeFields>();
    fields.painted.clear();
    // What covers a field is only known once the whole frame is there.
    if !std::mem::replace(&mut fields.is_placing, true) {
        window.defer(cx, show_painted);
    }
}

pub(super) fn paint(field: PaintedField, cx: &mut App) {
    if enabled(cx) {
        cx.global_mut::<NativeFields>().painted.push(field);
    }
}

fn show_painted(window: &mut Window, cx: &mut App) {
    let fields = cx.global_mut::<NativeFields>();
    fields.is_placing = false;
    let painted = std::mem::take(&mut fields.painted);
    let mut placed = HashMap::new();
    let mut fields = Vec::new();
    for PaintedField { input, hitbox, mut field } in painted {
        if field.visible.is_empty() {
            // Scrolled out of sight. Without its field the keyboard would close.
            if !field.focused {
                continue;
            }
            field.visible = Bounds::new(field.bounds.origin, Default::default());
        } else {
            let uncovered = uncovered_points(&hitbox, field.visible, window);
            if uncovered == 0 {
                continue;
            }
            field.partly_covered = uncovered < COVER_ACROSS.len() * COVER_DOWN.len();
        }
        let wanted = input.read(cx).field_text();
        let known = cx.global_mut::<NativeFields>().placed.remove(&field.id);
        if known.is_none_or(|known| known.kind != field.kind || known.holds != wanted) {
            field.write = Some(wanted.clone());
        }
        let window = window.window_handle();
        placed.insert(field.id, Placed { input: input.downgrade(), window, kind: field.kind, holds: wanted });
        fields.push(field);
    }
    let state = cx.global_mut::<NativeFields>();
    state.placed = placed;
    let host = state.host.clone();
    let shows_painted_text = |id: FieldId| fields.iter().any(|field| field.id == id && field.partly_covered);
    let active = host.show(&fields).filter(|active| !shows_painted_text(active.id));
    set_active(active, cx);
}

/// How many points of the field, out of a grid over it, a finger would reach.
fn uncovered_points(hitbox: &Hitbox, visible: Bounds<Pixels>, window: &Window) -> usize {
    // The text can lie a little lower than its box.
    let visible = visible.intersect(&hitbox.bounds);
    let at = |across: f32, down: f32| -> Point<Pixels> {
        visible.origin + point(visible.size.width * across, visible.size.height * down)
    };
    COVER_DOWN
        .into_iter()
        .flat_map(|down| COVER_ACROSS.map(|across| at(across, down)))
        .filter(|position| hitbox.is_hovered_at(*position, window))
        .count()
}

fn set_active(active: Option<Active>, cx: &mut App) {
    let state = cx.global_mut::<NativeFields>();
    let input = active.and_then(|active| Some(state.placed.get(&active.id)?.input.clone()));
    let before = std::mem::replace(&mut state.active, active);
    let input_before = std::mem::replace(&mut state.active_input, input.clone());
    if before == active {
        return;
    }
    let mut set = |input: Option<WeakEntity<TextInput>>, active: Option<Active>| {
        if let Some(input) = input.and_then(|input| input.upgrade()) {
            input.update(cx, |input, cx| {
                input.in_native_field = active;
                cx.notify();
            });
        }
    };
    if input_before != input {
        set(input_before, None);
    }
    set(input, active);
}

/// Runs `update` on the input under a real field, unless it is gone.
fn update<R>(
    id: FieldId,
    cx: &mut App,
    update: impl FnOnce(&mut TextInput, &mut Window, &mut Context<TextInput>) -> R,
) -> Option<R> {
    let placed = cx.try_global::<NativeFields>()?.placed.get(&id)?;
    let (input, window) = (placed.input.upgrade()?, placed.window);
    window.update(cx, |_, window, cx| input.update(cx, |input, cx| update(input, window, cx))).ok()
}

pub fn handle(id: FieldId, event: FieldEvent, cx: &mut App) {
    match event {
        FieldEvent::Focused => {
            set_active(Some(Active { id, text_height: None }), cx);
            update(id, cx, |input, window, cx| {
                if !input.focus_handle.is_focused(window) {
                    window.focus(&input.focus_handle, cx);
                }
            });
        }
        FieldEvent::Blurred => {
            if cx.try_global::<NativeFields>().and_then(|fields| fields.active).is_some_and(|active| active.id == id) {
                set_active(None, cx);
            }
            update(id, cx, |input, window, cx| {
                if input.focus_handle.is_focused(window) {
                    window.blur(cx);
                }
            });
        }
        FieldEvent::Edited { text, selection, composing } => {
            let text = SharedString::from(text);
            if let Some(placed) = cx.global_mut::<NativeFields>().placed.get_mut(&id) {
                placed.holds = FieldText { text: text.clone(), selection: selection.clone() };
            }
            update(id, cx, |input, window, cx| input.edit_from_field(&text, selection, composing, window, cx));
            write_answer(id, cx);
        }
    }
}

/// Puts what the app made of the last key into the real field, for example nothing once a task was
/// added. The next key can come before the next frame, and would add to the old text.
fn write_answer(id: FieldId, cx: &mut App) {
    // The app hears of a submission after the key was handled.
    cx.defer(move |cx| {
        let Some(wanted) = update(id, cx, |input, _, _| input.field_text()) else { return };
        let fields = cx.global_mut::<NativeFields>();
        let Some(placed) = fields.placed.get_mut(&id).filter(|placed| placed.holds != wanted) else { return };
        placed.holds = wanted.clone();
        let host = fields.host.clone();
        host.write(id, &wanted);
    });
}

/// Offers a key to the app before the real field takes it. Returns whether the app used it.
pub fn press_key(id: FieldId, keystroke: Keystroke, cx: &mut App) -> bool {
    let plain_enter = keystroke.key == "enter" && !keystroke.modifiers.modified();
    if plain_enter && update(id, cx, |input, _, _| input.leaves_newline_to_field()).unwrap_or(false) {
        return false;
    }
    let Some(window) = cx.try_global::<NativeFields>().and_then(|fields| Some(fields.placed.get(&id)?.window)) else {
        return false;
    };
    let pressed = KeyDownEvent { keystroke, is_held: false, prefer_character_input: false };
    let used = window
        .update(cx, |_, window, cx| !window.dispatch_event(PlatformInput::KeyDown(pressed), cx).propagate)
        .unwrap_or(false);
    write_answer(id, cx);
    used
}

/// Offers pasted text to the input. Returns whether the real field must leave it alone.
pub fn paste(id: FieldId, text: String, cx: &mut App) -> bool {
    let used = update(id, cx, |input, window, cx| input.paste_from_field(text, window, cx)).unwrap_or(false);
    write_answer(id, cx);
    used
}

impl TextInput {
    fn field_text(&self) -> FieldText {
        FieldText { text: self.content.clone(), selection: self.range_to_utf16(&self.selected_range) }
    }

    pub(super) fn field_kind(&self) -> FieldKind {
        match self.mode {
            _ if self.masked => FieldKind::Password,
            Mode::SingleLine => FieldKind::SingleLine,
            Mode::Wrapped | Mode::MultiLine => FieldKind::MultiLine,
        }
    }

    /// A list's next line gets its marker from the input. Any other new line is the field's.
    fn leaves_newline_to_field(&self) -> bool {
        self.mode == Mode::MultiLine && !self.read_only && self.list_continuation().is_none()
    }

    fn edit_from_field(
        &mut self,
        text: &str,
        selection: Range<usize>,
        composing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            self.selected_range = self.range_from_utf16(&selection);
            return;
        }
        let text = self.normalized(text);
        if text != self.content.as_ref() {
            self.replace_changed_part(&text, composing, window, cx);
        } else if !composing {
            self.marked_range = None;
        }
        self.selected_range = self.range_from_utf16(&selection);
        self.selection_reversed = false;
        cx.notify();
    }

    /// Replaces only what differs, because links and images in the text belong to their place.
    fn replace_changed_part(&mut self, text: &str, composing: bool, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::EntityInputHandler as _;
        let (range, inserted) = changed_part(&self.content, text);
        let range = Some(self.range_to_utf16(&range));
        if composing {
            self.replace_and_mark_text_in_range(range, inserted, None, window, cx);
            // Deleting inside a composition doesn't end it.
            self.marked_range.get_or_insert(self.selected_range.clone());
        } else {
            self.replace_text_in_range(range, inserted, window, cx);
        }
    }

    fn paste_from_field(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let takes_as_is = !text.contains(['\n', '\r']) || self.mode == Mode::MultiLine;
        if self.read_only || takes_as_is {
            return false;
        }
        self.paste_item(gpui::ClipboardItem::new_string(text), window, cx);
        true
    }
}

/// The smallest range of `before` that has to change to get `after`, and what replaces it.
fn changed_part<'a>(before: &str, after: &'a str) -> (Range<usize>, &'a str) {
    let shared = |one: &mut dyn Iterator<Item = char>, other: &mut dyn Iterator<Item = char>| -> usize {
        one.zip(other).take_while(|(left, right)| left == right).map(|(left, _)| left.len_utf8()).sum()
    };
    let start = shared(&mut before.chars(), &mut after.chars());
    let end = shared(&mut before[start..].chars().rev(), &mut after[start..].chars().rev());
    (start..before.len() - end, &after[start..after.len() - end])
}

#[cfg(test)]
#[path = "native_field_tests.rs"]
mod tests;
