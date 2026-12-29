//! How the habits and a habit's details share the window: one at a time in a compact window, side
//! by side in a wider one. Also what a dialog becomes where it would not fit.

use chrono::Local;
use fern_core::Id;
use fern_core::habit::HabitSection;
use gpui::{Entity, Focusable as _, FontWeight, anchored, deferred, point};
use ui::prelude::*;
use ui::{BottomSheet, FloatingActionButton, InputMode, Modal, PaneStack, WidthClass};

use desktop_common::layout::SIDEBAR_WIDTH;
use desktop_common::text_input::{Submitted, TextInput};
use fern_i18n as i18n;

use crate::{ConfirmAction, HabitGroupKind, HabitView, PendingFocus};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pane {
    Habits,
    Details,
}

const PANES: &[Pane] = &[Pane::Habits, Pane::Details];
const FLOATING_MARGIN: Pixels = px(16.);
/// The details' largest share of a medium window, so that the habits stay readable beside them.
const MEDIUM_DETAIL_SHARE: f32 = 0.52;
/// Below this a card has no room for a week that a finger can hit.
const MIN_WEEK_WIDTH: f32 = 372.;
/// Confirmations lie over the sheets, and over the sheets opened from those.
const CONFIRM_PRIORITY: usize = 3;

pub(crate) struct Panes {
    stack: PaneStack<Pane>,
    width: WidthClass,
    habits_width: Pixels,
}

impl Panes {
    pub(crate) fn new() -> Self {
        Self {
            stack: PaneStack::new(PANES, Pane::Habits),
            width: WidthClass::Expanded,
            habits_width: px(0.),
        }
    }

    pub(crate) fn fit(&mut self, window: &Window, detail_width: Pixels) {
        self.width = WidthClass::of(window);
        self.habits_width = window.viewport_size().width - px(SIDEBAR_WIDTH) - detail_width;
    }

    pub(crate) fn show(&mut self, pane: Pane) {
        self.stack.show(pane);
    }

    pub(crate) fn shows(&self, pane: Pane) -> bool {
        self.stack.shows(pane, self.width)
    }

    pub(crate) fn is_compact(&self) -> bool {
        self.width == WidthClass::Compact
    }

    pub(crate) fn is_expanded(&self) -> bool {
        self.width == WidthClass::Expanded
    }

    /// Whether a habit shows its last seven days rather than only one.
    pub(crate) fn has_room_for_week(&self) -> bool {
        self.is_expanded() || !self.is_compact() && self.habits_width >= px(MIN_WEEK_WIDTH)
    }
}

pub(crate) struct Dialog {
    pub id: &'static str,
    pub width: Pixels,
    /// Whether a click beside the card closes it. A tap always does.
    pub closes_outside: bool,
}

pub(crate) fn detail_width(preferred: f32, window: &Window) -> Pixels {
    let available = f32::from(window.viewport_size().width) - SIDEBAR_WIDTH;
    match WidthClass::of(window) {
        WidthClass::Medium => px(preferred.min(available * MEDIUM_DETAIL_SHARE)),
        _ => px(preferred),
    }
}

pub(crate) fn is_touch(cx: &App) -> bool {
    InputMode::of(cx).is_touch()
}

/// Small text beside a control, larger where it is read at arm's length and hit with a thumb.
pub(crate) fn control_label(cx: &App) -> LabelSize {
    if is_touch(cx) { LabelSize::Default } else { LabelSize::Small }
}

pub(crate) fn named(id: impl Into<SharedString>, content: impl IntoElement) -> Div {
    let id = id.into();
    div().test_id(move || id.to_string()).child(content)
}

pub(crate) fn named_row(id: impl Into<SharedString>, content: impl IntoElement) -> Div {
    named(id, content).w_full()
}

/// Does what Return does in `input`, which not every keyboard on a phone shows as such.
pub(crate) fn render_done_button(id: &'static str, input: &Entity<TextInput>, cx: &App) -> Option<Div> {
    let input = input.clone();
    is_touch(cx).then(|| {
        let button = IconButton::new(id, IconName::Check).aria_label(i18n::t(cx).save).on_click(move |_, _, cx| {
            input.update(cx, |input, cx| cx.emit(Submitted(input.text().to_owned())));
        });
        named(id, button).flex_none()
    })
}

impl HabitView {
    /// From the details to the habits, and from the archived ones to the active ones. The shell
    /// calls this in a compact window once nothing is left to close.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.panes.stack.back(self.panes.width) {
            if !self.show_archived {
                return false;
            }
            self.show_habits(false, cx);
        }
        self.focus_or_defer(PendingFocus::View, Some(window), cx);
        cx.notify();
        true
    }

    pub fn go_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.panes.stack.back(self.panes.width) {
            self.selected_date = None;
            self.show_habits(false, cx);
        }
        self.focus_or_defer(PendingFocus::View, Some(window), cx);
        cx.notify();
    }

    pub(crate) fn show_habits(&mut self, archived: bool, cx: &mut Context<Self>) {
        if self.show_archived != archived {
            self.selected = None;
        }
        self.show_archived = archived;
        self.header_menu_open = false;
        self.grid_scroll.set_offset(point(px(0.), px(0.)));
        if archived {
            self.selected_date = None;
        }
        cx.notify();
    }

    /// The selection marks the habit in the details. Alone it would look like a row that stayed
    /// pressed.
    pub(crate) fn marks_selection(&self, cx: &App) -> bool {
        self.panes.shows(Pane::Details) || !is_touch(cx)
    }

    pub(crate) fn uses_sheets(&self, cx: &App) -> bool {
        self.panes.is_compact() && is_touch(cx)
    }

    /// For the box around a field: the text itself answers a tap only as far as its lines reach.
    pub(crate) fn focus_on_click(
        input: &Entity<TextInput>,
        cx: &Context<Self>,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        let input = input.clone();
        cx.listener(move |this, _, window, cx| this.focus_field(&input, window, cx))
    }

    /// Focuses a field the user has just asked for, so a phone opens its keyboard too.
    pub(crate) fn focus_field(&mut self, input: &Entity<TextInput>, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_focus = None;
        window.focus(&input.focus_handle(cx), cx);
        if is_touch(cx) {
            desktop_common::touch_keyboard::request(window, cx);
        }
    }

    pub(crate) fn render_add_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        (self.panes.is_compact() && !self.show_archived).then(|| {
            div()
                .absolute()
                .right(FLOATING_MARGIN)
                .bottom(FLOATING_MARGIN)
                .child(
                    FloatingActionButton::new("habit-floating-add", IconName::Plus, i18n::t(cx).habit_add_title).on_click(
                        cx.listener(|this, _, window, cx| this.open_create_modal(HabitSection::Others, window, cx)),
                    ),
                )
                .into_any_element()
        })
    }

    /// The room below the last habit that lets it scroll clear of the add button.
    pub(crate) fn list_end(&self) -> Pixels {
        if self.panes.is_compact() { FloatingActionButton::SIZE + FLOATING_MARGIN * 2. } else { px(24.) }
    }

    /// Shows `content` as a bottom sheet for a finger on a phone, and as a card elsewhere.
    pub(crate) fn render_dialog(
        &self,
        dialog: Dialog,
        content: Vec<AnyElement>,
        close: fn(&mut Self, &mut Window, &mut Context<Self>),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Dialog { id, width, closes_outside } = dialog;
        if !self.uses_sheets(cx) {
            let mut card = Modal::new(id).width(width).children(content);
            if closes_outside || is_touch(cx) {
                card = card.on_dismiss(cx.listener(move |this, _, window, cx| close(this, window, cx)));
            }
            return self.over_window(card, 0, window, cx);
        }
        let view = cx.entity().downgrade();
        let content = v_flex().test_id(move || id.to_owned()).px_2().pb_2().gap_4().children(content);
        BottomSheet::new(id, content)
            .priority(0)
            .on_dismiss(move |window, cx| {
                view.update(cx, |this, cx| close(this, window, cx)).ok();
            })
            .into_any_element()
    }

    pub(crate) fn render_confirmation(&self, dialog: impl IntoElement, window: &Window, cx: &App) -> AnyElement {
        self.over_window(dialog, CONFIRM_PRIORITY, window, cx)
    }

    /// Lays a dialog over the shell's bars too. It then also has the window's whole height to
    /// itself, instead of leaving room for the keyboard a second time.
    pub(crate) fn over_window(&self, dialog: impl IntoElement, priority: usize, window: &Window, cx: &App) -> AnyElement {
        if self.panes.is_expanded() && !is_touch(cx) {
            return dialog.into_any_element();
        }
        let size = window.viewport_size();
        let layer = div().relative().w(size.width).h(size.height).child(dialog);
        deferred(anchored().position(point(px(0.), px(0.))).child(layer)).with_priority(priority).into_any_element()
    }

    /// The title of a menu that a sheet shows away from what it belongs to.
    pub(crate) fn sheet_title(&self, title: String, cx: &App) -> Option<Div> {
        self.uses_sheets(cx).then(|| {
            div().px_2().pb_2().child(Label::new(title).weight(FontWeight::SEMIBOLD).truncate())
        })
    }

    pub(crate) fn close_log(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.log_modal = None;
        self.focus_or_defer(PendingFocus::View, Some(window), cx);
        cx.notify();
    }

    pub(crate) fn close_amount(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.amount_modal = None;
        self.focus_or_defer(PendingFocus::View, Some(window), cx);
        cx.notify();
    }

    pub(crate) fn close_cycles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cycles_modal = None;
        self.focus_or_defer(PendingFocus::View, Some(window), cx);
        cx.notify();
    }

    /// Closes the log, after asking if a sheet pulled down by accident would lose what was typed.
    pub(crate) fn leave_log(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.asks_before_losing_edits(cx) {
            self.close_log(window, cx);
        }
    }

    pub(crate) fn leave_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.asks_before_losing_edits(cx) {
            self.close_edit_modal(Some(window), cx);
        }
    }

    /// Asks whether to discard, where an open form has changes and is easily closed by accident.
    pub(crate) fn asks_before_losing_edits(&mut self, cx: &mut Context<Self>) -> bool {
        // A reminder's log may lie over a habit's form.
        let changed = match &self.log_modal {
            Some(log) => log.is_changed(cx),
            None => self.editing.as_ref().is_some_and(|edit| edit.is_changed(cx)),
        };
        let asks = changed && is_touch(cx);
        if asks {
            self.confirm = Some(ConfirmAction::DiscardChanges);
            cx.notify();
        }
        asks
    }

    /// Moves a habit past the one shown beside it, for a finger, which can't drag it.
    pub(crate) fn move_habit(&mut self, id: Id, step: isize, cx: &mut Context<Self>) {
        let Some(section) = self.habits.iter().find(|habit| habit.id == id).map(|habit| habit.section) else { return };
        let shown = self.shown_beside(id, cx);
        let Some(position) = shown.iter().position(|other| *other == id) else { return };
        let Some(neighbour) = position.checked_add_signed(step).and_then(|target| shown.get(target)) else { return };
        let before = if step < 0 {
            Some(*neighbour)
        } else {
            // A day's filter may hide habits after the neighbour. They stay behind both.
            let in_section = self.habits.iter().filter(|habit| !habit.archived && habit.section == section);
            in_section.map(|habit| habit.id).filter(|other| *other != id).skip_while(|other| other != neighbour).nth(1)
        };
        self.reorder_habit_drop(id, section, before, cx);
    }

    /// The habits listed together with this one, in their order.
    pub(crate) fn shown_beside(&self, id: Id, cx: &App) -> Vec<Id> {
        self.visible_sections(&self.habits, Local::now().date_naive(), cx)
            .into_iter()
            .filter(|group| matches!(group.kind, HabitGroupKind::Section { .. }))
            .map(|group| group.habits.into_iter().map(|habit| habit.id).collect::<Vec<_>>())
            .find(|group| group.contains(&id))
            .unwrap_or_default()
    }

    pub(crate) fn move_section(&mut self, id: Id, step: isize, cx: &mut Context<Self>) {
        let mut order: Vec<Id> = self.sections.iter().map(|section| section.id).collect();
        let Some(position) = order.iter().position(|other| *other == id) else { return };
        let Some(target) = position.checked_add_signed(step).filter(|target| *target < order.len()) else { return };
        order.swap(position, target);
        self.save_section_order(&order, cx);
    }

    /// "Move Up" and "Move Down" for the item at `position` of `count`. They stay in the menu at
    /// either end, so that the rows keep their places while a finger taps repeatedly.
    pub(crate) fn render_move_items(
        &self,
        position: Option<usize>,
        count: usize,
        move_by: impl Fn(&mut Self, isize, &mut Context<Self>) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let strings = i18n::t(cx);
        let Some(position) = position.filter(|_| is_touch(cx) && count > 1) else { return Vec::new() };
        [
            ("habit-move-up", IconName::ArrowUp, strings.move_up, -1, position > 0),
            ("habit-move-down", IconName::ArrowDown, strings.move_down, 1, position + 1 < count),
        ]
        .map(|(id, icon, label, step, enabled)| {
            let move_by = move_by.clone();
            let item = ListItem::new(id)
                .start_slot(Icon::new(icon).color(Color::Muted))
                .child(Label::new(label))
                .on_click(cx.listener(move |this, _, _, cx| move_by(this, step, cx)));
            named_row(id, item).when(!enabled, |row| row.opacity(0.4))
        })
        .into()
    }
}
