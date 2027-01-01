//! The matrix where there is no room or no mouse for it. A compact window shows the four quadrants
//! as they lie, one of them alone, or one task. Also what stands in for dragging and hovering.

use std::rc::Rc;

use chrono::{Local, NaiveDate};
use desktop_common::{layout, touch, touch_keyboard};
use fern_core::{Id, Task};
use fern_i18n as i18n;
use gpui::{Div, Entity, Focusable, FontWeight, ScrollHandle};
use task_ui::{row_layout, task_rows};
use ui::prelude::*;
use ui::{BottomSheet, FloatingActionButton, TouchHighlight, WidthClass, adaptive::TOUCH_TARGET, motion};

use super::dialogs::MatrixNotice;
use super::{MatrixView, TextInput};

const FLOATING_MARGIN: Pixels = px(16.);
const EDGE: Pixels = px(12.);
const GRID_GAP: Pixels = px(8.);
/// Dialogs lie over the sheets and over the menus that open from those.
/// A card lies under the popovers that open from it, and those lie at 1 and 2.
pub(crate) const CARD_PRIORITY: usize = 0;
pub(crate) const CONFIRM_PRIORITY: usize = 3;
const NOTICE_PRIORITY: usize = 1;
/// The details' left border, which divides them from nothing when they fill the window.
const DETAIL_DIVIDER: Pixels = px(1.);

pub(super) struct CompactState {
    width: WidthClass,
    /// The quadrant that has the window to itself.
    pub(super) quadrant: Option<usize>,
    /// What was typed in the add sheet when it closed.
    pub(super) add_draft: String,
    scrolls: [ScrollHandle; 4],
}

impl Default for CompactState {
    fn default() -> Self {
        Self {
            width: WidthClass::Expanded,
            quadrant: None,
            add_draft: String::new(),
            scrolls: std::array::from_fn(|_| ScrollHandle::new()),
        }
    }
}

fn tone_color(tone: task_rows::DeadlineTone) -> Color {
    match tone {
        task_rows::DeadlineTone::Muted => Color::Muted,
        task_rows::DeadlineTone::Warning => Color::Warning,
        task_rows::DeadlineTone::Error => Color::Error,
    }
}

type PickQuadrant = Rc<dyn Fn(&mut MatrixView, usize, &mut Window, &mut Context<MatrixView>)>;

impl MatrixView {
    pub(super) fn sync_width_class(&mut self, window: &Window) {
        self.compact.width = WidthClass::of(window);
    }

    pub(super) fn is_compact(&self) -> bool {
        self.compact.width == WidthClass::Compact
    }

    /// Whether menus offer what is otherwise done by dragging, and notices float over the tasks.
    /// The wide layout under a mouse has neither.
    pub(super) fn is_adapted(&self, cx: &App) -> bool {
        self.compact.width != WidthClass::Expanded || touch::active(cx)
    }

    /// From a quadrant to all four. An open task counts as something to close first.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.is_compact() || self.compact.quadrant.take().is_none() {
            return false;
        }
        window.focus(&self.focus, cx);
        cx.notify();
        true
    }

    pub fn go_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_detail_card(cx);
        self.go_back(window, cx);
    }

    fn open_quadrant(&mut self, quadrant: usize, cx: &mut Context<Self>) {
        self.compact.quadrant = Some(quadrant);
        cx.notify();
    }

    /// A selection leads the arrow keys. Under a finger it would look like a row that stayed pressed.
    pub(super) fn marks_selection(&self, cx: &App) -> bool {
        !touch::active(cx)
    }

    pub(super) fn matching_quadrants(&self, task: &Task) -> [bool; 4] {
        let today = Local::now().date_naive();
        let list_tree = fern_core::ListTree::build(&self.lists);
        std::array::from_fn(|quadrant| {
            self.rules[quadrant].matches_with_context(task, today, &self.tag_families, Some(&list_tree))
        })
    }

    /// The quadrants as tiles, laid out as on the screen behind them.
    pub(super) fn captioned(caption: &'static str, tiles: AnyElement) -> Div {
        v_flex()
            .px_2()
            .pt_1()
            .pb_2()
            .gap_2()
            .child(Label::new(caption).size(LabelSize::XSmall).color(Color::Muted))
            .child(tiles)
    }

    pub(super) fn render_quadrant_tiles(
        &self,
        id: &'static str,
        chosen: [bool; 4],
        pick: impl Fn(&mut Self, usize, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pick: PickQuadrant = Rc::new(pick);
        let [first, second, third, fourth] =
            self.quadrant_order.map(|quadrant| self.render_quadrant_tile(id, quadrant, chosen[quadrant], pick.clone(), cx));
        let pair = || h_flex().w_full().items_stretch().gap_2();
        v_flex()
            .w_full()
            .gap_2()
            .child(pair().child(first).child(second))
            .child(pair().child(third).child(fourth))
            .into_any_element()
    }

    fn render_quadrant_tile(
        &self,
        id: &'static str,
        quadrant: usize,
        chosen: bool,
        pick: PickQuadrant,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let color = Self::quadrant_color(quadrant, &theme);
        let (_, title) = self.quadrant_title(quadrant, i18n::t(cx));
        h_flex()
            .id((id, quadrant))
            .test_id(move || format!("{id}-{quadrant}"))
            .role(gpui::Role::Button)
            .aria_label(title.clone())
            .relative()
            .flex_1()
            .min_w_0()
            .min_h(TOUCH_TARGET)
            .px(px(10.))
            .py_1()
            .gap_2()
            .rounded(px(8.))
            .border_1()
            .border_color(if chosen { color } else { theme.colors().border })
            .when(chosen, |el| el.bg(color.opacity(0.12)))
            .cursor_pointer()
            .hover(|style| style.bg(theme.colors().element_hover))
            .child(TouchHighlight::new("press"))
            .child(Self::render_numeral(quadrant, &theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(Label::new(title).size(LabelSize::Small)),
            )
            .on_click(cx.listener(move |this, _, window, cx| pick(this, quadrant, window, cx)))
            .into_any_element()
    }

    /// Lays a dialog over the shell's bars too. It then has the window's whole height to itself,
    /// instead of leaving room for the keyboard a second time.
    pub(super) fn over_window(&self, dialog: AnyElement, priority: usize, window: &Window, cx: &App) -> AnyElement {
        if !self.is_adapted(cx) {
            return dialog;
        }
        ui::over_window(dialog, priority, window).into_any_element()
    }

    pub(super) fn focus_field(input: &Entity<TextInput>, window: &mut Window, cx: &mut App) {
        window.focus(&input.focus_handle(cx), cx);
        if touch::active(cx) {
            touch_keyboard::request(window, cx);
        }
    }

    pub(super) fn render_compact(&mut self, today: NaiveDate, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let detail = self.detail_task.and(self.detail.clone());
        let (id, content, from) = match (detail, self.compact.quadrant) {
            (Some(detail), quadrant) => ("matrix-task-pane", self.render_compact_detail(detail, quadrant, window, cx), 24.),
            (None, Some(quadrant)) => ("matrix-quadrant-pane", self.render_compact_quadrant(quadrant, today, window, cx), 24.),
            (None, None) => ("matrix-overview", self.render_overview(today, window, cx), 0.),
        };
        div()
            .relative()
            .size_full()
            .child(motion::appear(id, div().size_full().child(content), from, 0.))
            .children(self.render_add_button(cx))
            .children(self.render_add_sheet(cx))
            .into_any_element()
    }

    fn render_overview(&mut self, today: NaiveDate, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let [first, second, third, fourth] = self.quadrant_order;
        let pair = |left, right, at_bottom: bool, cx: &mut Context<Self>| {
            h_flex()
                .flex_1()
                .min_h_0()
                .items_stretch()
                .gap(GRID_GAP)
                .child(self.render_overview_quadrant(left, today, false, cx))
                .child(self.render_overview_quadrant(right, today, at_bottom, cx))
        };
        let top = pair(first, second, false, cx);
        let bottom = pair(third, fourth, true, cx);
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .mt(layout::header_inset(window, cx))
                    .h(px(56.))
                    .flex_none()
                    .pl(px(16.))
                    .pr(px(8.))
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Label::new(i18n::t(cx).section_matrix)
                                .size(LabelSize::Large)
                                .weight(FontWeight::SEMIBOLD)
                                .truncate(),
                        ),
                    )
                    .child(self.render_profile_switcher(cx))
                    .child(self.render_header_menu(cx)),
            )
            .child(v_flex().flex_1().min_h_0().px(GRID_GAP).pb(GRID_GAP).gap(GRID_GAP).child(top).child(bottom))
            .into_any_element()
    }

    /// One of four on the screen: titles and dates, without what only fits a wider column.
    fn render_overview_quadrant(
        &self,
        quadrant: usize,
        today: NaiveDate,
        under_add_button: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let (numeral, title) = self.quadrant_title(quadrant, strings);
        let cache = &self.cache[quadrant];
        let completed = cache.completed.iter().filter(|_| self.show_completed);
        let tasks: Vec<AnyElement> = cache
            .groups
            .iter()
            .flat_map(|(_, tasks)| tasks)
            .chain(completed)
            .map(|task| self.render_overview_task(task, quadrant, today, cx))
            .collect();
        let body = if tasks.is_empty() {
            div()
                .id("no-tasks")
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(Label::new(strings.no_tasks).size(LabelSize::Small).color(Color::Muted))
                .on_click(cx.listener(move |this, _, _, cx| this.open_quadrant(quadrant, cx)))
                .into_any_element()
        } else {
            let rows = v_flex()
                .id("tasks")
                .pb(if under_add_button { FloatingActionButton::SIZE + FLOATING_MARGIN } else { px(4.) })
                .children(tasks);
            v_scroll("scroll", rows).track_scroll(&self.compact.scrolls[quadrant]).compact().flex_1().min_h_0().into_any_element()
        };
        v_flex()
            .id(("overview-quadrant", quadrant))
            .test_id(move || format!("matrix-overview-{quadrant}"))
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded(px(12.))
            .overflow_hidden()
            .bg(theme.colors().matrix_background)
            .child(
                h_flex()
                    .id("header")
                    .test_id(move || format!("matrix-open-{quadrant}"))
                    .role(gpui::Role::Button)
                    .aria_label(format!("{numeral}. {title}"))
                    .relative()
                    .flex_none()
                    .min_h(TOUCH_TARGET)
                    .px(px(10.))
                    .py_1()
                    .gap_1p5()
                    .cursor_pointer()
                    .child(TouchHighlight::new("press"))
                    .child(Self::render_numeral(quadrant, &theme))
                    .child(
                        div().flex_1().min_w_0().line_clamp(2).text_ellipsis().child(
                            Label::new(title)
                                .size(LabelSize::Small)
                                .weight(FontWeight::SEMIBOLD)
                                .color(Color::Custom(Self::quadrant_text_color(quadrant, &theme))),
                        ),
                    )
                    .when(cache.open_count > 0, |el| {
                        el.child(Label::new(cache.open_count.to_string()).size(LabelSize::Small).color(Color::Muted))
                    })
                    .child(Icon::new(IconName::ChevronRight).size(IconSize::XSmall).color(Color::Muted))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_quadrant(quadrant, cx))),
            )
            .child(body)
            .into_any_element()
    }

    fn render_overview_task(&self, task: &Task, quadrant: usize, today: NaiveDate, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let id = task.id;
        let completed = task.is_completed();
        let due = task_rows::task_row_due_label(task, today, strings, self.preferences.countdown_dates, cx)
            .map(|(label, overdue)| (label, if overdue { tone_color(task_rows::overdue_due_tone(task, today)) } else { Color::Accent }))
            .or_else(|| {
                task_rows::deadline_badge_with(task, today, self.preferences.countdown_dates, completed, strings)
                    .map(|(label, tone, _)| (label, tone_color(tone)))
            });
        let title = Label::new(task.title.clone())
            .size(LabelSize::Small)
            .color(if completed { Color::Muted } else { Color::Default });
        let row = h_flex()
            .id(SharedString::from(format!("overview-{quadrant}-task-{id}")))
            .test_id(move || format!("matrix-task-{id}"))
            .relative()
            .flex_none()
            .min_h(TOUCH_TARGET)
            .items_start()
            .px(px(10.))
            .py(px(6.))
            .gap(px(8.))
            .child(TouchHighlight::new("press"))
            .child(h_flex().flex_none().h(px(17.)).child(self.render_marker(task, quadrant, cx)))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.))
                    .child(
                        div()
                            .line_height(px(17.))
                            .line_clamp(row_layout::TITLE_LINES)
                            .text_ellipsis()
                            .when(completed, |el| el.line_through())
                            .child(title),
                    )
                    .children(due.map(|(label, color)| {
                        Label::new(label)
                            .size(LabelSize::XSmall)
                            .color(if completed { Color::Muted } else { color })
                            .truncate()
                    })),
            );
        self.bind_task_row(row, id, quadrant, cx).into_any_element()
    }

    fn render_pane_bar(&self, window: &Window, cx: &mut Context<Self>) -> ui::HorizontalStack {
        h_flex()
            .flex_none()
            .mt(layout::header_inset(window, cx))
            .h(px(56.))
            .px(px(8.))
            .gap_1p5()
            .child(
                div().flex_none().test_id(|| "matrix-back".to_owned()).child(
                    IconButton::new("matrix-back", IconName::ChevronLeft)
                        .size(TOUCH_TARGET)
                        .aria_label(i18n::t(cx).back)
                        .on_click(cx.listener(|this, _, window, cx| {
                            if !this.try_dismiss_transient(window, cx) {
                                this.go_back(window, cx);
                            }
                        })),
                ),
            )
    }

    fn render_compact_quadrant(&self, quadrant: usize, today: NaiveDate, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let (_, title) = self.quadrant_title(quadrant, strings);
        let count = self.cache[quadrant].open_count;
        let rows = self.render_quadrant_rows(quadrant, today, window.viewport_size().width - EDGE * 2., cx);
        let body = if rows.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(EmptyState::new(IconName::Inbox, strings.no_tasks))
                .into_any_element()
        } else {
            let rows = v_flex()
                .id(("quadrant-pane-tasks", quadrant))
                .px(EDGE)
                .pb(FloatingActionButton::SIZE + FLOATING_MARGIN * 2.)
                .children(rows);
            v_scroll(("quadrant-pane-scroll", quadrant), rows).flex_1().min_h_0().into_any_element()
        };
        v_flex()
            .test_id(move || format!("matrix-pane-{quadrant}"))
            .size_full()
            .child(
                self.render_pane_bar(window, cx)
                    .child(Self::render_numeral(quadrant, &theme))
                    .child(
                        div().flex_1().min_w_0().line_clamp(2).text_ellipsis().child(
                            Label::new(title)
                                .weight(FontWeight::SEMIBOLD)
                                .color(Color::Custom(Self::quadrant_text_color(quadrant, &theme))),
                        ),
                    )
                    .when(count > 0, |el| el.child(Label::new(count.to_string()).size(LabelSize::Small).color(Color::Muted)))
                    .child(self.render_quadrant_menu(quadrant, cx)),
            )
            .child(body)
            .into_any_element()
    }

    fn render_compact_detail(
        &self,
        detail: Entity<super::TaskDetail>,
        quadrant: Option<usize>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let strings = i18n::t(cx);
        let title = quadrant.map_or(strings.section_matrix.into(), |quadrant| self.quadrant_title(quadrant, strings).1);
        v_flex()
            .size_full()
            .child(
                self.render_pane_bar(window, cx)
                    .child(div().flex_1().min_w_0().child(Label::new(title).color(Color::Muted).truncate())),
            )
            .child(div().flex_1().min_h_0().w_full().overflow_hidden().child(div().size_full().ml(-DETAIL_DIVIDER).child(detail)))
            .into_any_element()
    }

    fn render_add_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        (self.detail_task.is_none() && self.adding.is_none()).then(|| {
            div()
                .absolute()
                .right(FLOATING_MARGIN)
                .bottom(FLOATING_MARGIN)
                .child(
                    FloatingActionButton::new("matrix-floating-add", IconName::Plus, i18n::t(cx).add_task).on_click(
                        cx.listener(|this, _, window, cx| {
                            let quadrant = this.compact.quadrant.unwrap_or(this.quadrant_order[0]);
                            this.start_add(quadrant, window, cx);
                        }),
                    ),
                )
                .into_any_element()
        })
    }

    fn render_add_sheet(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (quadrant, input) = self.adding.as_ref().map(|(quadrant, input)| (*quadrant, input))?;
        let strings = i18n::t(cx);
        let chosen = std::array::from_fn(|other| other == quadrant);
        let tiles = self.render_quadrant_tiles(
            "matrix-add-to",
            chosen,
            |this, quadrant, window, cx| {
                if let Some((current, input)) = this.adding.as_mut() {
                    *current = quadrant;
                    Self::focus_field(&input.clone(), window, cx);
                }
                cx.notify();
            },
            cx,
        );
        let focused = input.clone();
        let submitted = input.clone();
        let content = v_flex()
            .test_id(|| "matrix-add-sheet".to_owned())
            .px_2()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .min_h(TOUCH_TARGET)
                    .child(
                        div()
                            .id("matrix-add-field")
                            .test_id(move || format!("matrix-add-input-{quadrant}"))
                            .flex_1()
                            .min_w_0()
                            .text_size(px(16.))
                            .on_click(move |_, window, cx| Self::focus_field(&focused, window, cx))
                            .child(input.clone()),
                    )
                    .child(
                        div().flex_none().test_id(|| "matrix-add-submit".to_owned()).child(
                            Button::new("matrix-add-submit", strings.add)
                                .variant(ButtonVariant::Primary)
                                .disabled(input.read(cx).text().trim().is_empty())
                                .on_click(move |_, _, cx| {
                                    submitted.update(cx, |input, cx| {
                                        cx.emit(super::Submitted(input.text().to_owned()));
                                    });
                                }),
                        ),
                    ),
            )
            .child(tiles)
            .children(self.notice.as_ref().map(|notice| self.render_notice_bar(notice, cx)));
        let view = cx.entity().downgrade();
        Some(
            BottomSheet::new("matrix-add-sheet", content)
                .priority(0)
                .on_dismiss(move |window, cx| {
                    view.update(cx, |this, cx| this.close_add(window, cx)).ok();
                })
                .into_any_element(),
        )
    }

    pub(super) fn close_add(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((_, input)) = self.adding.take() else { return false };
        if self.is_compact() {
            self.compact.add_draft = input.read(cx).text().to_owned();
            touch_keyboard::dismiss(window, cx);
        }
        window.focus(&self.focus, cx);
        cx.notify();
        true
    }

    /// Floats the notice over the tasks, clear of the add button. An open add sheet shows it itself.
    pub(super) fn render_floating_notice(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let notice = self.notice.as_ref()?;
        if !self.is_adapted(cx) || (self.is_compact() && self.adding.is_some()) {
            return None;
        }
        let clearance = if self.is_compact() && self.detail_task.is_none() {
            FloatingActionButton::SIZE + FLOATING_MARGIN
        } else {
            px(0.)
        };
        let bar = div().max_w_full().rounded(px(8.)).shadow_md().child(self.render_notice_bar(notice, cx));
        let floating = div()
            .absolute()
            .left(FLOATING_MARGIN)
            .right(FLOATING_MARGIN)
            .bottom(clearance + FLOATING_MARGIN)
            .flex()
            .justify_center()
            .child(motion::appear("matrix-notice", bar, 0., 8.))
            .into_any_element();
        let under_card = self.detail_task.is_some() && !self.is_compact();
        Some(if under_card { self.over_window(floating, NOTICE_PRIORITY, window, cx) } else { floating })
    }

    fn render_notice_bar(&self, notice: &MatrixNotice, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let strings = i18n::t(cx);
        let colors = cx.theme().colors();
        let (message, color) = notice.message(strings);
        h_flex()
            .id("matrix-notice-bar")
            .test_id(|| "matrix-notice".to_owned())
            .occlude()
            .min_w_0()
            .max_w_full()
            .min_h(TOUCH_TARGET)
            .pl_4()
            .rounded(px(8.))
            .border_1()
            .border_color(colors.border)
            .bg(colors.elevated_surface_background)
            .child(
                div()
                    .min_w_0()
                    .py_1()
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(Label::new(message).size(LabelSize::Small).color(color)),
            )
            .child(match notice {
                MatrixNotice::Undo(..) => div()
                    .id("matrix-undo")
                    .test_id(|| "matrix-undo".to_owned())
                    .relative()
                    .flex_none()
                    .h(TOUCH_TARGET)
                    .px_4()
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .child(TouchHighlight::new("press"))
                    .child(Label::new(strings.undo).size(LabelSize::Small).color(Color::Accent))
                    .on_click(cx.listener(|this, _, _, cx| this.apply_undo(cx)))
                    .into_any_element(),
                _ => IconButton::new("matrix-dismiss-notice", IconName::X)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .aria_label(strings.close)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.notice = None;
                        cx.notify();
                    }))
                    .into_any_element(),
            })
    }

    pub(super) fn apply_undo(&mut self, cx: &mut Context<Self>) {
        let Some(MatrixNotice::Undo(action, _)) = self.notice.take() else { return };
        match action.apply(&self.store) {
            Ok(()) => {
                desktop_common::celebration::cancel_task(cx);
                self.tasks_changed(cx);
            }
            Err(err) => {
                desktop_common::logging::log_error("matrix_ui", format!("failed to undo: {err:#}"));
                self.show_notice(MatrixNotice::Failed, cx);
            }
        }
        self.reload(cx);
    }

    /// Where the task can go within its group, up and down.
    pub(super) fn neighbours(&self, id: Id, quadrant: usize) -> (Option<Id>, Option<Id>) {
        let position = self.cache[quadrant]
            .groups
            .iter()
            .find_map(|(_, tasks)| tasks.iter().position(|task| task.id == id).map(|place| (tasks, place)));
        position.map_or((None, None), |(tasks, place)| {
            (place.checked_sub(1).map(|above| tasks[above].id), tasks.get(place + 1).map(|below| below.id))
        })
    }

    pub(super) fn swap_tasks(&mut self, id: Id, other: Id, quadrant: usize, cx: &mut Context<Self>) {
        let mut order = self.open_order(quadrant);
        let place = |wanted: Id| order.iter().position(|task| *task == wanted);
        if let (Some(from), Some(to)) = (place(id), place(other)) {
            order.swap(from, to);
            self.save_manual_order(quadrant, order, cx);
        }
    }
}
