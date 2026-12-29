//! Which of the lists, the tasks and the details show, by the window's width: one in a compact
//! window, two in a medium one, all of them in an expanded one.

use super::*;
use gpui::Edges;
use ui::{BottomSheet, FloatingActionButton, PaneStack, WidthClass, adaptive};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pane {
    Lists,
    Tasks,
    Details,
}

const PANES: &[Pane] = &[Pane::Lists, Pane::Tasks, Pane::Details];
const FLOATING_MARGIN: Pixels = px(16.);
/// The details' largest share of a medium window: they stay the wider pane without squeezing
/// the tasks.
const MEDIUM_DETAIL_SHARE: f32 = 0.54;
const MEDIUM_LISTS_SHARE: f32 = 0.4;

pub(super) struct PaneState {
    stack: PaneStack<Pane>,
    width: WidthClass,
    shell_edges: Edges<bool>,
    add_sheet: bool,
}

impl PaneState {
    pub(super) fn new(window: &Window) -> Self {
        Self {
            stack: PaneStack::new(PANES, Pane::Tasks),
            width: WidthClass::of(window),
            shell_edges: Edges::default(),
            add_sheet: false,
        }
    }

    pub(super) fn is_compact(&self) -> bool {
        self.width == WidthClass::Compact
    }

    pub(super) fn is_expanded(&self) -> bool {
        self.width == WidthClass::Expanded
    }

    pub(super) fn shows(&self, pane: Pane) -> bool {
        self.stack.shows(pane, self.width)
    }

    pub(super) fn show(&mut self, pane: Pane) {
        self.stack.show(pane);
    }

    /// Whether the details have the window to themselves. An edit that takes the task out of the
    /// view then keeps it open, and a deletion leads back to the tasks, not to another task.
    pub(super) fn details_alone(&self) -> bool {
        self.is_compact() && self.current() == Pane::Details
    }

    pub(super) fn current(&self) -> Pane {
        self.stack.current()
    }
}

impl TodoView {
    /// Edges where the shell's own bars already keep clear of the notch, the home indicator and
    /// the keyboard. The view pads the others itself.
    pub fn set_shell_edges(&mut self, edges: Edges<bool>, cx: &mut Context<Self>) {
        self.panes.shell_edges = edges;
        cx.notify();
    }

    /// Whether [`Self::go_back`] would uncover another pane.
    pub fn can_go_back(&self) -> bool {
        self.panes.stack.can_go_back(self.panes.width)
    }

    /// From the details to the tasks, and in a compact window from the tasks to the lists. A shell
    /// calls this for its own back button after `dismiss_transient` had nothing to close.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let leaves_details = self.panes.shows(Pane::Details);
        if !self.panes.stack.back(self.panes.width) {
            return false;
        }
        if leaves_details {
            self.list_activity = None;
            // A board shows its details only for a chosen task.
            if self.uses_board_layout() {
                self.selected = None;
                self.detail.update(cx, |detail, cx| detail.show(None, cx));
            }
        }
        window.focus(&self.list_focus, cx);
        cx.notify();
        true
    }

    pub fn focus_list(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.list_focus, cx);
    }

    /// To the tasks, from the lists before them or the details after them.
    pub fn go_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panes.shows(Pane::Details) {
            self.go_back(window, cx);
        }
        self.show_pane(Pane::Tasks, cx);
    }

    pub(super) fn show_pane(&mut self, pane: Pane, cx: &mut Context<Self>) {
        self.panes.show(pane);
        cx.notify();
    }

    /// Opens the task where the window has room for it.
    pub(super) fn open_task(&mut self, id: Id, cx: &mut Context<Self>) {
        self.select(id, cx);
        self.show_pane(Pane::Details, cx);
    }

    /// Whether a click on a task's title opens the task rather than editing the title in place.
    pub(super) fn title_opens_task(&self, cx: &App) -> bool {
        !self.panes.is_expanded() || crate::touch::active(cx)
    }

    /// The selection marks the task in the details. Alone under a finger it would only look like
    /// a row that stayed pressed.
    pub(super) fn marks_selection(&self, cx: &App) -> bool {
        self.panes.shows(Pane::Details) || self.is_multi_selecting() || !crate::touch::active(cx)
    }

    pub(super) fn lists_shown(&self) -> bool {
        match self.panes.width {
            WidthClass::Compact => self.panes.shows(Pane::Lists),
            WidthClass::Medium => self.show_lists && self.panes.shows(Pane::Lists),
            WidthClass::Expanded => self.show_lists,
        }
    }

    pub(super) fn sync_width_class(&mut self, window: &Window, cx: &mut Context<Self>) {
        let width = WidthClass::of(window);
        if self.panes.width == width {
            return;
        }
        self.panes.width = width;
        // What was typed in the add field stays in sight in the sheet that replaces it.
        self.panes.add_sheet = self.panes.is_compact() && !self.quick_add.input.read(cx).text().is_empty();
        self.sync_detail_inset(cx);
        cx.notify();
    }

    /// The room the window's system bars and keyboard leave free of this view.
    pub(super) fn safe_edges(&self, window: &Window) -> Edges<Pixels> {
        let visible = adaptive::visible_bounds(window);
        let viewport = window.viewport_size();
        let shell = self.panes.shell_edges;
        let clear = |covered: Pixels, by_shell: bool| if by_shell { px(0.) } else { covered.max(px(0.)) };
        Edges {
            top: clear(visible.top(), shell.top),
            right: clear(viewport.width - visible.right(), shell.right),
            bottom: clear(viewport.height - visible.bottom(), shell.bottom),
            left: clear(visible.left(), shell.left),
        }
    }

    /// The lists' and the details' widths where not every pane fits.
    pub(super) fn narrow_pane_widths(&self, view_width: f32, client_width: f32) -> (f32, f32) {
        if self.panes.is_compact() {
            (client_width, client_width)
        } else {
            (
                self.lists_width.min(view_width * MEDIUM_LISTS_SHARE),
                self.detail_width.min(view_width * MEDIUM_DETAIL_SHARE),
            )
        }
    }

    /// The button before the tasks' title: it leads to the lists, by whatever way the width has.
    pub(super) fn render_lists_button(&self, cx: &mut Context<Self>) -> IconButton {
        let strings = i18n::t(cx);
        if self.panes.is_compact() {
            IconButton::new("open-lists", IconName::Menu)
                .aria_label(strings.lists)
                .on_click(cx.listener(|this, _, _, cx| this.show_pane(Pane::Lists, cx)))
        } else if self.can_go_back() {
            IconButton::new("pane-back", IconName::ChevronLeft)
                .aria_label(strings.back)
                .tooltip(Tooltip::text(strings.back))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.go_back(window, cx);
                }))
        } else {
            IconButton::new("toggle-sidebar", IconName::PanelLeft)
                .tooltip(Tooltip::text(strings.toggle_sidebar))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_lists(cx)))
        }
    }

    /// The bar over a pane that has a compact window to itself.
    fn render_pane_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let strings = i18n::t(cx);
        let details = self.panes.current() == Pane::Details;
        let title = self.view_title(strings, cx);
        h_flex()
            .debug_selector(|| "pane-bar".to_owned())
            .flex_none()
            .mt(crate::title_bar::header_inset(window, cx))
            .min_h(px(60.))
            .px(px(8.))
            .gap_1()
            .child(if details {
                div().flex_none().test_id(|| "pane-back".to_owned()).child(
                    IconButton::new("pane-back", IconName::ChevronLeft)
                        .size(adaptive::TOUCH_TARGET)
                        .aria_label(strings.back)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.go_back(window, cx);
                        })),
                )
            } else {
                div().flex_none().test_id(|| "open-lists".to_owned()).child(self.render_lists_button(cx))
            })
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(title)
                        .weight(if details { FontWeight::NORMAL } else { FontWeight::BOLD })
                        .color(if details { Color::Muted } else { Color::Default })
                        .truncate(),
                ),
            )
    }

    pub(super) fn render_compact_details(
        &self,
        strings: &'static Strings,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let content = match self.list_activity.clone() {
            Some(entries) => self.render_list_activity(&entries, false, window, cx),
            None if self.is_multi_selecting() => self.render_batch_panel(strings, window, cx).into_any_element(),
            None => self.detail.clone().into_any_element(),
        };
        v_flex()
            .size_full()
            .child(self.render_pane_bar(window, cx))
            // The details' left border divides them from the tasks, which are not beside them.
            .child(div().flex_1().min_h_0().w_full().overflow_hidden().child(div().size_full().ml(px(-1.)).child(content)))
            .into_any_element()
    }

    pub(super) fn render_compact_summary(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .size_full()
            .child(self.render_pane_bar(window, cx))
            .child(div().flex_1().min_h_0().w_full().child(self.summary.clone()))
            .into_any_element()
    }

    pub(super) fn opens_add_sheet(&self) -> bool {
        self.panes.is_compact()
    }

    pub(super) fn open_add_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panes.show(Pane::Tasks);
        self.panes.add_sheet = true;
        window.focus(&self.quick_add.input.focus_handle(cx), cx);
        desktop_common::touch_keyboard::request(window, cx);
        cx.notify();
    }

    /// Closes the add sheet. What was typed is there again when it opens.
    pub(super) fn close_add_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !std::mem::take(&mut self.panes.add_sheet) {
            return false;
        }
        window.focus(&self.list_focus, cx);
        desktop_common::touch_keyboard::dismiss(window, cx);
        cx.notify();
        true
    }

    pub(super) fn add_sheet_open(&self) -> bool {
        self.panes.is_compact() && self.panes.add_sheet && self.quick_add.batch_add_pending.is_none()
    }

    pub(super) fn render_add_button(&self, edges: Edges<Pixels>, strings: &'static Strings, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.panes.is_compact()
            && self.panes.current() == Pane::Tasks
            && !self.panes.add_sheet
            && !self.is_read_only_view()
            && self.view != View::Summary
            && !self.is_multi_selecting();
        shown.then(|| {
            div()
                .absolute()
                .right(edges.right + FLOATING_MARGIN)
                .bottom(edges.bottom + FLOATING_MARGIN)
                .child(
                    FloatingActionButton::new("floating-add", IconName::Plus, strings.add_task)
                        .on_click(cx.listener(|this, _, window, cx| this.open_add_sheet(window, cx))),
                )
                .into_any_element()
        })
    }

    /// How far what floats over the tasks' bottom edge keeps from it, to clear the add button.
    pub(super) fn floating_clearance(&self) -> Pixels {
        if self.panes.is_compact() { FloatingActionButton::SIZE + FLOATING_MARGIN } else { px(0.) }
    }

    pub(super) fn render_add_sheet(&self, strings: &'static Strings, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.add_sheet_open() {
            return None;
        }
        let input_focus = self.quick_add.input.focus_handle(cx);
        let content = v_flex()
            .test_id(|| "add-sheet".to_owned())
            .px_2()
            .gap_3()
            .child(
                div()
                    .py_1()
                    .text_size(px(16.))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&input_focus, cx))
                    .child(self.render_add_input(strings, cx)),
            )
            .child(self.render_add_toolbar(strings, window, cx).min_h(adaptive::TOUCH_TARGET).ml(px(-10.)));
        let view = cx.entity().downgrade();
        Some(
            BottomSheet::new("add-task-sheet", content)
                .priority(0)
                .on_dismiss(move |window, cx| {
                    view.update(cx, |this, cx| this.close_add_sheet(window, cx)).ok();
                })
                .into_any_element(),
        )
    }
}
