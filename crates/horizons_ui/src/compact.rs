//! The section in a compact window: one period at a time, chosen from the chips on top and turned
//! with the arrows beside its name. Also what stands in for dragging and hovering under a finger.

use chrono::NaiveDate;
use fern_core::{Horizon, Id, Task};
use fern_i18n::{self as i18n, Strings};
use gpui::{AnyElement, Context, FontWeight, MouseButton, SharedString, Window, div, px};
use ui::prelude::*;
use ui::{
    BottomSheet, FloatingActionButton, IconButton, IconName, InputMode, Label, LabelSize, ListItem, TouchHighlight,
    WidthClass, popover, v_scroll,
};

use crate::column::{ColumnSpec, ColumnTarget, HorizonSlot};
use crate::drawer::ActivePopover;
use crate::HorizonsView;

const HEADER_HEIGHT: Pixels = px(60.);
const FLOATING_MARGIN: Pixels = px(16.);

/// The period a compact window shows, as steps from the current one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ShownPeriod {
    pub(crate) slot: HorizonSlot,
    pub(crate) offset: i32,
}

impl Default for ShownPeriod {
    fn default() -> Self {
        Self { slot: HorizonSlot::Today, offset: 0 }
    }
}

pub(crate) fn is_touch(cx: &App) -> bool {
    InputMode::of(cx).is_touch()
}

pub(crate) fn named(id: impl Into<SharedString>, content: impl IntoElement) -> Div {
    let id = id.into();
    div().test_id(move || id.to_string()).child(content)
}

/// Text sized for a mouse, or larger where it is read at arm's length.
pub(crate) fn text_size(mouse: f32, touch: f32, cx: &App) -> Pixels {
    px(if is_touch(cx) { touch } else { mouse })
}

impl HorizonsView {
    /// From a task's details to its period. The shell calls this in a compact window once nothing
    /// is left to close.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.detail_task.is_none() {
            return false;
        }
        self.close_drawer(window, cx);
        true
    }

    /// To today, from whatever is open.
    pub fn go_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.go_back(window, cx) {
            self.show_period(HorizonSlot::Today, 0, cx);
        }
    }

    pub(crate) fn uses_sheets(&self, cx: &App) -> bool {
        self.compact && is_touch(cx)
    }

    pub(crate) fn fit(&mut self, window: &Window) {
        self.compact = WidthClass::of(window) == WidthClass::Compact;
    }

    pub(crate) fn show_period(&mut self, slot: HorizonSlot, offset: i32, cx: &mut Context<Self>) {
        self.shown = ShownPeriod { slot, offset };
        self.chips_scroll.scroll_to_item(slot as usize);
        self.inline_add = None;
        cx.notify();
    }

    fn shown_target(&self, today: NaiveDate) -> ColumnTarget {
        if self.shown.slot == HorizonSlot::Inbox && self.has_active_filters() {
            ColumnTarget::Unscheduled
        } else {
            self.shown.slot.target(today).shift(self.shown.offset)
        }
    }

    pub(crate) fn render_compact(&self, today: NaiveDate, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(task_id) = self.detail_task {
            return self.render_compact_details(task_id, today, cx);
        }
        let strings = i18n::t(cx);
        let target = self.shown_target(today);
        let slot = Some(self.shown.slot);
        let mut spec = match target {
            ColumnTarget::Inbox | ColumnTarget::Unscheduled => self.build_inbox_column(target, slot, strings),
            ColumnTarget::Day(day) => self.build_day_column(day, today, slot, strings),
            ColumnTarget::Horizon(horizon) => {
                self.build_horizon_column(horizon, today, slot, self.shown.slot == HorizonSlot::Week, strings)
            }
        };
        spec.empty_hint = Some(match target {
            ColumnTarget::Inbox => strings.horizons_empty_inbox,
            _ => strings.no_tasks,
        });
        let key = target.debug_key();
        let heading = self.render_period_heading(&spec, today, cx);
        let body = self
            .render_column_body(&spec, today, FloatingActionButton::SIZE + FLOATING_MARGIN * 2., cx)
            .when(self.show_prompt, |el| el.child(self.render_reflection_prompt(cx)));
        v_flex()
            .size_full()
            .relative()
            .child(self.render_compact_header(cx))
            .child(self.render_period_chips(today, cx))
            .child(heading)
            .child(
                div()
                    .test_id(|| "horizons-period".to_owned())
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(v_scroll(SharedString::from(format!("horizons-period-{key}")), body).flex_1().min_h_0()),
            )
            .child(
                div().absolute().right(FLOATING_MARGIN).bottom(FLOATING_MARGIN).child(
                    FloatingActionButton::new("horizons-floating-add", IconName::Plus, strings.add_task).on_click(
                        cx.listener(move |this, _, window, cx| this.start_inline_add(target, window, cx)),
                    ),
                ),
            )
            .children(self.render_add_sheet(today, window, cx))
            .into_any_element()
    }

    fn open_count(&self, slot: HorizonSlot, today: NaiveDate, strings: &Strings) -> usize {
        let column = match slot.target(today) {
            ColumnTarget::Inbox | ColumnTarget::Unscheduled => return self.open_inbox_count(),
            ColumnTarget::Day(day) => self.build_day_column(day, today, None, strings),
            ColumnTarget::Horizon(horizon) => {
                self.build_horizon_column(horizon, today, None, slot == HorizonSlot::Week, strings)
            }
        };
        column.tasks.iter().chain(&column.rollover).filter(|task| !task.is_completed()).count()
    }

    fn render_compact_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let strings = i18n::t(cx);
        let filtered = self.has_active_filters() || self.show_completed;
        h_flex()
            .flex_none()
            .h(HEADER_HEIGHT)
            .pl(px(16.))
            .pr(px(8.))
            .gap_1()
            .child(
                div().flex_1().min_w_0().text_size(px(20.)).font_weight(FontWeight::BOLD).truncate().child(
                    strings.section_horizons,
                ),
            )
            .child(self.render_popover_button(
                "horizons-btn-filter",
                IconName::Funnel,
                ActivePopover::Filter,
                filtered,
                strings.horizons_filter_title,
                cx,
            ))
            .child(self.render_popover_button(
                "horizons-btn-options",
                IconName::Settings2,
                ActivePopover::Options,
                false,
                strings.more,
                cx,
            ))
    }

    fn render_period_chips(&self, today: NaiveDate, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let strings = i18n::t(cx);
        let colors = cx.theme().colors().clone();
        h_flex()
            .id("horizons-chips")
            .flex_none()
            .w_full()
            .overflow_x_scroll()
            .track_scroll(&self.chips_scroll)
            .px(px(12.))
            .gap_1()
            .children(HorizonSlot::ALL.map(|slot| {
                let chosen = slot == self.shown.slot;
                let key = slot.key();
                let label = if slot == HorizonSlot::Inbox { self.inbox_label(strings) } else { slot.full_label(strings) };
                let count = self.open_count(slot, today, strings);
                let pill = h_flex()
                    .h(px(32.))
                    .px_3()
                    .gap_1p5()
                    .rounded(px(16.))
                    .when(chosen, |el| el.bg(colors.accent.opacity(0.2)))
                    .when(!chosen, |el| el.hover(|style| style.bg(colors.element_hover)))
                    .child(Label::new(label).color(if chosen { Color::Accent } else { Color::Muted }))
                    .when(count > 0, |el| {
                        el.child(
                            Label::new(count.to_string())
                                .size(LabelSize::Small)
                                .color(if chosen { Color::Accent } else { Color::Custom(colors.text_muted.opacity(0.7)) }),
                        )
                    });
                h_flex()
                    .id(SharedString::from(format!("horizons-chip-{key}")))
                    .test_id(move || format!("horizons-chip-{key}"))
                    .flex_none()
                    .h(touch_size(px(32.), cx))
                    .cursor_pointer()
                    .when(is_touch(cx), |el| el.active(|style| style.opacity(0.7)))
                    .child(pill)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_period(slot, 0, cx)))
            }))
    }

    fn render_period_heading(
        &self,
        spec: &ColumnSpec<'_>,
        today: NaiveDate,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let strings = i18n::t(cx);
        let ShownPeriod { slot, offset } = self.shown;
        let turns = !matches!(slot, HorizonSlot::Inbox | HorizonSlot::Life);
        let arrow = |id: &'static str, icon, step: i32, cx: &mut Context<Self>| {
            let label = spec.target.shift(step).label(today, strings);
            named(
                id,
                IconButton::new(id, icon)
                    .aria_label(label)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_period(slot, offset.saturating_add(step), cx))),
            )
            .flex_none()
        };
        h_flex()
            .flex_none()
            .min_h(px(52.))
            .pl(px(16.))
            .pr(px(8.))
            .gap_1()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div().text_size(px(18.)).line_height(px(24.)).font_weight(FontWeight::BOLD).truncate().child(
                            spec.title.clone(),
                        ),
                    )
                    .when_some(spec.subtitle.clone(), |el, subtitle| {
                        el.child(Label::new(subtitle).size(LabelSize::Small).color(Color::Muted).truncate())
                    }),
            )
            .when(turns, |el| {
                el.child(arrow("horizons-period-previous", IconName::ChevronLeft, -1, cx))
                    .when(offset != 0, |el| {
                        el.child(
                            div()
                                .id("horizons-period-current")
                                .test_id(|| "horizons-period-current".to_owned())
                                .flex_none()
                                .h(touch_size(px(28.), cx))
                                .px_2()
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .child(Label::new(strings.horizons_jump_today).color(Color::Accent))
                                .on_click(cx.listener(move |this, _, _, cx| this.show_period(slot, 0, cx))),
                        )
                    })
                    .child(arrow("horizons-period-next", IconName::ChevronRight, 1, cx))
            })
    }

    /// Stays open after a task was added, so that several can follow each other.
    fn render_add_sheet(&self, today: NaiveDate, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (target, input, _) = self.inline_add.as_ref()?;
        let colors = cx.theme().colors();
        let submit = input.clone();
        let field = h_flex()
            .gap_2()
            .child(
                h_flex()
                    .id("horizons-add-field")
                    .test_id(|| "horizons-add-field".to_owned())
                    .on_click(desktop_common::touch_keyboard::focus_on_click(input))
                    .flex_1()
                    .min_w_0()
                    .h(touch_size(px(36.), cx))
                    .px_3()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(colors.border)
                    .child(div().flex_1().min_w_0().child(input.clone())),
            )
            .child(named(
                "horizons-add-submit",
                IconButton::new("horizons-add-submit", IconName::ArrowUp)
                    .icon_color(Color::Accent)
                    .aria_label(i18n::t(cx).add_task)
                    .on_click(move |_, _, cx| {
                        submit.update(cx, |input, cx| {
                            cx.emit(desktop_common::text_input::Submitted(input.text().to_owned()));
                        });
                    }),
            ));
        let content = v_flex()
            .test_id(|| "horizons-add".to_owned())
            .max_h(BottomSheet::content_height(window))
            .px_3()
            .pb_2()
            .gap_2()
            .child(Label::new(target.label(today, i18n::t(cx))).weight(FontWeight::SEMIBOLD).truncate())
            .child(field);
        let view = cx.entity().downgrade();
        let sheet = BottomSheet::new("horizons-add-sheet", content).on_dismiss(move |window, cx| {
            view.update(cx, |this, cx| {
                this.inline_add = None;
                window.focus(&this.focus_handle, cx);
                cx.notify();
            })
            .ok();
        });
        Some(sheet.into_any_element())
    }

    fn render_compact_details(&self, task_id: Id, today: NaiveDate, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let title = self.shown_target(today).label(today, strings);
        v_flex()
            .test_id(|| "horizons-details".to_owned())
            .size_full()
            .child(
                h_flex()
                    .flex_none()
                    .h(HEADER_HEIGHT)
                    .px(px(8.))
                    .gap_1()
                    .child(named(
                        "horizons-back",
                        IconButton::new("horizons-back", IconName::ChevronLeft).aria_label(strings.back).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.go_back(window, cx);
                            }),
                        ),
                    ))
                    .child(div().flex_1().min_w_0().child(Label::new(title).color(Color::Muted).truncate())),
            )
            .child(
                h_flex()
                    .id("horizons-destinations")
                    .flex_none()
                    .w_full()
                    .overflow_x_scroll()
                    .px(px(16.))
                    .pb_2()
                    .gap_2()
                    .children(self.render_destination_chips(task_id, today, cx)),
            )
            .child(div().flex_1().min_h_0().w_full().overflow_hidden().child(
                // The details' left border would divide them from nothing here.
                div().size_full().ml(px(-1.)).child(self.detail.clone()),
            ))
            .into_any_element()
    }

    /// Opens what a finger can do instead of dragging the task to another column.
    pub(crate) fn open_task_menu(&mut self, task_id: Id, cx: &mut Context<Self>) {
        self.active_popover = None;
        self.task_menu = Some(task_id);
        cx.notify();
    }

    pub(crate) fn render_task_menu(&self, task: &Task, today: NaiveDate, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let task_id = task.id;
        let title = if task.title.is_empty() { strings.untitled.to_owned() } else { task.title.clone() };
        let tomorrow = ColumnTarget::Day(today).shift(1);
        let destinations = [
            ("today", HorizonSlot::Today.target(today)),
            ("tomorrow", tomorrow),
            ("week", HorizonSlot::Week.target(today)),
            ("next-week", HorizonSlot::Week.target(today).shift(1)),
            ("month", HorizonSlot::Month.target(today)),
            ("quarter", HorizonSlot::Quarter.target(today)),
            ("year", HorizonSlot::Year.target(today)),
            ("decade", HorizonSlot::Decade.target(today)),
            ("life", ColumnTarget::Horizon(Horizon::Life)),
            ("none", ColumnTarget::Unscheduled),
        ];
        let current = match (task.due_date, task.horizon) {
            (Some(day), _) => ColumnTarget::Day(day),
            (None, Some(horizon)) => ColumnTarget::Horizon(horizon),
            (None, None) => ColumnTarget::Unscheduled,
        };
        popover(cx)
            .test_id(|| "horizons-task-menu".to_owned())
            .min_w(px(240.))
            .max_w(px(360.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.task_menu = None;
                cx.notify();
            }))
            .child(
                v_flex()
                    .px_2()
                    .pb_1()
                    .child(Label::new(title).weight(FontWeight::SEMIBOLD).truncate())
                    .child(Label::new(strings.move_to).size(LabelSize::Small).color(Color::Muted)),
            )
            .children(destinations.map(|(key, target)| {
                let here = target == current;
                let id = SharedString::from(format!("horizons-move-{key}"));
                let item = ListItem::new(id.clone())
                    .child(Label::new(target.label(today, strings)).color(if here { Color::Accent } else { Color::Default }))
                    .when(here, |item| {
                        item.end_slot(Icon::new(IconName::Check).size(IconSize::XSmall).color(Color::Accent))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.task_menu = None;
                        this.handle_drop_on_column(task_id, target, cx);
                        cx.notify();
                    }));
                named(id, item)
            }))
            .into_any_element()
    }

    /// The feedback for a finger on a row.
    pub(crate) fn press_highlight(&self, task_id: Id) -> TouchHighlight {
        TouchHighlight::new(("horizons-press", task_id.as_u128() as u64))
    }

    /// Keeps a window that becomes compact at what the wide one showed.
    pub(crate) fn remember_mode(&mut self) {
        if let Some(slot) = HorizonSlot::ALL.into_iter().find(|slot| slot.zoom_mode() == Some(self.mode)) {
            self.shown = ShownPeriod { slot, offset: self.period_offset };
        }
    }
}
