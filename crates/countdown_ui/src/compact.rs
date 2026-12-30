//! The section under a finger or in a compact window: one column of cards, an add button within a
//! thumb's reach, and sheets in place of menus and the dialog.

use fern_i18n as i18n;
use gpui::{FocusHandle, Focusable as _, FontWeight};
use ui::prelude::*;
use ui::{ConfirmDialog, FloatingActionButton, InputMode, Placement, PopoverAttachment, over_window};

use crate::modal::Draft;
use crate::CountdownView;

const FLOATING_MARGIN: Pixels = px(16.);
/// Confirmations lie over the sheets, and over the sheets opened from those.
pub(crate) const CONFIRM_PRIORITY: usize = 3;

pub(crate) fn is_touch(cx: &App) -> bool {
    InputMode::of(cx).is_touch()
}

pub(crate) fn named(id: impl Into<SharedString>, content: impl IntoElement) -> Div {
    let id = id.into();
    div().test_id(move || id.to_string()).child(content)
}

impl CountdownView {
    /// From the archived countdowns to the active ones. The shell calls this in a compact window
    /// once nothing is left to close.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !std::mem::take(&mut self.show_archived) {
            return false;
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
        true
    }

    pub(crate) fn uses_sheets(&self, cx: &App) -> bool {
        self.compact && is_touch(cx)
    }

    /// The title of a menu that a sheet shows away from what it belongs to.
    pub(crate) fn sheet_title(&self, title: String, cx: &App) -> Option<Div> {
        self.uses_sheets(cx)
            .then(|| div().px_2().pb_2().child(Label::new(title).weight(FontWeight::SEMIBOLD).truncate()))
    }

    pub(crate) fn render_add_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        (self.compact && !self.show_archived).then(|| {
            div()
                .absolute()
                .right(FLOATING_MARGIN)
                .bottom(FLOATING_MARGIN)
                .child(
                    FloatingActionButton::new("countdown-floating-add", IconName::Plus, i18n::t(cx).countdown_new)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.add_menu = true;
                            cx.notify();
                        })),
                )
                .when(self.add_menu, |el| {
                    el.child(PopoverAttachment::new(Placement::AboveRight, self.render_add_menu(cx)))
                })
                .into_any_element()
        })
    }

    pub(crate) fn render_archive_title(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let strings = i18n::t(cx);
        h_flex()
            .ml(px(-12.))
            .gap_1()
            .child(named(
                "countdown-back",
                IconButton::new("countdown-back", IconName::ChevronLeft).aria_label(strings.back).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.go_back(window, cx);
                    },
                )),
            ))
            .child(Label::new(strings.habit_archived).size(LabelSize::Large).weight(FontWeight::SEMIBOLD))
    }

    /// The room below the last card that lets it scroll clear of the add button.
    pub(crate) fn list_end(&self) -> Pixels {
        if self.compact { FloatingActionButton::SIZE + FLOATING_MARGIN * 2. } else { px(0.) }
    }

    /// Where the focus goes inside the dialog when nothing in it was tapped. The name would open the
    /// keyboard, which covers half of a phone.
    pub(crate) fn draft_focus(&self, draft: &Draft, cx: &App) -> FocusHandle {
        if is_touch(cx) { self.focus_handle.clone() } else { draft.name.focus_handle(cx) }
    }

    /// Closes the dialog, after asking if a sheet pulled down by accident would lose something.
    pub(crate) fn leave_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.asks_before_losing_edits(cx) {
            cx.notify();
        } else {
            self.close_draft(Some(window), cx);
        }
    }

    pub(crate) fn asks_before_losing_edits(&mut self, cx: &App) -> bool {
        self.confirm_discard = is_touch(cx) && self.draft.as_ref().is_some_and(|draft| draft.is_changed(cx));
        self.confirm_discard
    }

    pub(crate) fn render_confirm_discard(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let strings = i18n::t(cx);
        self.confirm_discard.then(|| {
            let dialog = ConfirmDialog::new(
                "countdown-discard",
                strings.habit_discard_confirm,
                strings.cancel,
                strings.focus_discard,
            )
            .width(px(340.))
            .destructive(true)
            .on_cancel(cx.listener(|this, _, _, cx| {
                this.confirm_discard = false;
                cx.notify();
            }))
            .on_confirm(cx.listener(|this, _, window, cx| this.close_draft(Some(window), cx)));
            over_window(dialog, CONFIRM_PRIORITY, window).into_any_element()
        })
    }
}

/// A popover leaves room for a control of a mouse's size. A finger's is taller, and would be covered.
pub(crate) fn under_field(placement: Placement, content: Div, cx: &App) -> AnyElement {
    let popover = PopoverAttachment::new(placement, content);
    if !is_touch(cx) {
        return popover.into_any_element();
    }
    div().absolute().left_0().right_0().bottom_0().h(px(30.)).child(popover).into_any_element()
}
