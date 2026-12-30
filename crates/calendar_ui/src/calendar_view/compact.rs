//! The calendar in a compact window: one column under a header of its own, with sheets for what
//! lies beside or over the grid in a wider one.

use chrono::{Datelike, NaiveDate, NaiveTime};
use gpui::{FontWeight, ListAlignment, ListState};
use ui::prelude::*;
use ui::{
    BottomSheet, FloatingActionButton, Placement, PopoverAttachment, Swipe, WidthClass,
    adaptive::TOUCH_TARGET, on_swipe, popover,
};

use crate::calendar;
use crate::i18n;

use super::{CalendarMode, CalendarView, TaskEditor};

const FLOATING_MARGIN: Pixels = px(16.);
const CARD_SHEET_HEIGHT: Pixels = px(520.);
const ALL_DAY_HEIGHT: Pixels = px(200.);

/// Lays swipes to the previous and the next page over an element.
pub(super) fn page_turns(
    id: &'static str,
    turn: fn(&mut CalendarView, i32, &mut Context<CalendarView>),
    window: &mut Window,
    cx: &mut Context<CalendarView>,
) -> [AnyElement; 2] {
    [(Swipe::ToPrevious, -1), (Swipe::ToNext, 1)].map(|(swipe, delta)| {
        let view = cx.entity().downgrade();
        on_swipe((id, delta as usize).into(), swipe, window, cx, move |_, cx| {
            view.update(cx, |this, cx| turn(this, delta, cx)).ok();
        })
        .into_any_element()
    })
}

pub(super) struct CompactState {
    width: WidthClass,
    opened: bool,
    /// The month the day picker shows.
    pub(super) day_picker: Option<NaiveDate>,
    pub(super) filters_open: bool,
    /// The view and its first day that the current one was opened from, which going back returns to.
    pub(super) opened_from: Option<(CalendarMode, NaiveDate)>,
    pub(super) agenda: ListState,
    pub(super) agenda_start: Option<NaiveDate>,
    /// The day the agenda is scrolled to, when that isn't its first.
    pub(super) agenda_scrolled_to: Option<NaiveDate>,
}

impl CompactState {
    pub(super) fn new(window: &Window) -> Self {
        Self {
            width: WidthClass::of(window),
            opened: false,
            day_picker: None,
            filters_open: false,
            opened_from: None,
            agenda: ListState::new(0, ListAlignment::Top, px(400.)),
            agenda_start: None,
            agenda_scrolled_to: None,
        }
    }
}

impl CalendarView {
    pub(super) fn is_compact(&self) -> bool {
        self.compact.width == WidthClass::Compact
    }

    pub(super) fn has_many_columns(&self) -> bool {
        !matches!(self.mode, CalendarMode::Day | CalendarMode::MultiDay(1))
    }

    pub(super) fn has_narrow_columns(&self) -> bool {
        self.is_compact() && self.has_many_columns()
    }

    pub(super) fn shows_card_beside(&self, id: fern_core::Id, day: NaiveDate) -> bool {
        !self.is_compact() && self.card.is_some_and(|card| card.anchor == id && card.day == day)
    }

    /// A month's cells are too small to read on a phone, so there the calendar first opens on the
    /// agenda. Later resizing keeps whichever view is in use.
    pub(super) fn sync_width_class(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.compact.width = WidthClass::of(window);
        if !std::mem::replace(&mut self.compact.opened, true) && self.is_compact() && self.mode == CalendarMode::Month {
            self.apply_mode(CalendarMode::Agenda, cx);
        }
    }

    /// From a day or a month to the view it was opened from.
    pub fn go_back(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.is_compact() || !self.finish_task_before_navigation(cx) {
            return false;
        }
        let Some((mode, first)) = self.compact.opened_from.take() else { return false };
        let day = self.anchor;
        self.selected_day = Some(day);
        if let CalendarMode::MultiDay(days) = mode
            && (0..i64::from(days)).contains(&(day - first).num_days())
        {
            self.anchor = first;
            self.month = calendar::month_start(first);
        }
        self.apply_mode(mode, cx);
        true
    }

    pub fn go_home(&mut self, cx: &mut Context<Self>) {
        self.go_back(cx);
        self.go_to_today(cx);
    }

    pub(super) fn open_day(&mut self, day: NaiveDate, cx: &mut Context<Self>) {
        if self.finish_task_before_navigation(cx) {
            let from = (self.mode, self.anchor);
            self.select_day(day, cx);
            self.set_mode(CalendarMode::Day, cx);
            self.compact.opened_from = Some(from);
        }
    }

    pub(super) fn open_timed_task_editor(&mut self, day: NaiveDate, time: NaiveTime, window: &mut Window, cx: &mut Context<Self>) {
        if self.finish_task_before_navigation(cx) {
            self.create_task_editor(day, None, Some(time), window, cx);
        }
    }

    pub(super) fn dismiss_compact_sheet(&mut self, cx: &mut Context<Self>) -> bool {
        let closed = self.compact.day_picker.take().is_some()
            || std::mem::take(&mut self.compact.filters_open)
            || (self.is_compact() && self.arrange.take().is_some());
        if closed {
            cx.notify();
        }
        closed
    }

    fn shows_today(&self, today: NaiveDate, cx: &App) -> bool {
        match self.mode {
            CalendarMode::Agenda => self.agenda_start() == today && self.compact.agenda_scrolled_to.is_none(),
            CalendarMode::Year => self.month.year() == today.year(),
            CalendarMode::Month | CalendarMode::MultiWeek(_) => self.new_task_day(today, cx) == today,
            _ => self.shown_days(cx).contains(&today),
        }
    }

    pub(super) fn mode_label(&self, strings: &fern_i18n::Strings) -> &'static str {
        match self.mode {
            CalendarMode::Week => strings.week,
            CalendarMode::Day => strings.day,
            CalendarMode::MultiDay(_) => strings.multi_day,
            CalendarMode::Month => strings.month,
            CalendarMode::Agenda => strings.agenda,
            CalendarMode::Year => strings.year,
            CalendarMode::MultiWeek(_) => strings.multi_week,
        }
    }

    /// The month, or for days across two of them "Dec – Jan 2027".
    fn compact_title(&self, strings: &fern_i18n::Strings, cx: &App) -> String {
        let days = match self.mode {
            CalendarMode::Year => return self.month.year().to_string(),
            CalendarMode::Week | CalendarMode::MultiDay(_) => self.shown_days(cx),
            _ => Vec::new(),
        };
        match (days.first(), days.last()) {
            (Some(first), Some(last)) if calendar::month_start(*first) != calendar::month_start(*last) => format!(
                "{} – {} {}",
                strings.months_short[first.month0() as usize],
                strings.months_short[last.month0() as usize],
                last.year(),
            ),
            _ => {
                let scrolled_to = self.compact.agenda_scrolled_to.filter(|_| self.mode == CalendarMode::Agenda);
                calendar::month_title(scrolled_to.unwrap_or_else(|| self.toolbar_month(cx)), strings)
            }
        }
    }

    fn toggle_compact_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.finish_task_before_navigation(cx) {
            return;
        }
        let shown = self.toolbar_month(cx);
        if matches!(self.mode, CalendarMode::Month | CalendarMode::MultiWeek(_)) {
            self.month_picker_open = Some(shown.year());
        } else {
            self.compact.day_picker = Some(calendar::month_start(shown));
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(super) fn render_compact_header(&self, today: NaiveDate, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let strings = i18n::t(cx);
        let hover = cx.theme().colors().ghost_element_hover;
        let shown_month = self.toolbar_month(cx);
        let is_year = self.mode == CalendarMode::Year;
        let picker = if let Some(month) = self.compact.day_picker {
            Some(self.render_day_picker(month, today, cx))
        } else {
            self.month_picker_open.map(|year| self.render_month_picker_popover(year, shown_month, today, cx))
        };
        let page = |id: &'static str, icon: IconName, delta: i32| {
            div().flex_none().test_id(move || id.to_owned()).child(
                IconButton::new(id, icon)
                    .size(TOUCH_TARGET)
                    .icon_size(IconSize::Small)
                    .disabled(!self.can_shift(delta))
                    .on_click(cx.listener(move |this, _, _, cx| this.shift(delta, cx))),
            )
        };
        h_flex()
            .debug_selector(|| "calendar-toolbar".to_owned())
            .flex_none()
            .mt(crate::title_bar::header_inset(window, cx))
            .h(px(60.))
            .px_2()
            .gap_1()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .child(
                        h_flex()
                            .id("calendar-month-title")
                            .test_id(|| "calendar-month-title".to_owned())
                            .relative()
                            .max_w_full()
                            .h(TOUCH_TARGET)
                            .px_2()
                            .gap_1()
                            .rounded(px(8.))
                            .child(
                                div().min_w_0().child(
                                    Label::new(self.compact_title(strings, cx))
                                        .size(LabelSize::Large)
                                        .weight(FontWeight::BOLD)
                                        .truncate(),
                                ),
                            )
                            .when(!is_year, |el| {
                                el.cursor_pointer()
                                    .child(Icon::new(IconName::ChevronDown).size(IconSize::Small).color(Color::Muted))
                                    .child(ui::TouchHighlight::new("calendar-month-title-press"))
                                    .on_click(cx.listener(|this, _, window, cx| this.toggle_compact_picker(window, cx)))
                            }),
                    )
                    .when_some(picker, |el, picker| {
                        el.child(PopoverAttachment::new(Placement::BelowLeft, picker))
                    }),
            )
            .when(is_year, |el| {
                el.child(page("calendar-prev", IconName::ChevronLeft, -1))
                    .child(page("calendar-next", IconName::ChevronRight, 1))
            })
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        h_flex()
                            .id("calendar-mode")
                            .test_id(|| "calendar-mode-button".to_owned())
                            .relative()
                            .h(TOUCH_TARGET)
                            .max_w(px(150.))
                            .px_2()
                            .gap_1()
                            .rounded(px(8.))
                            .cursor_pointer()
                            .hover(|style| style.bg(hover))
                            .child(div().min_w_0().child(Label::new(self.mode_label(strings)).truncate()))
                            .child(Icon::new(IconName::ChevronDown).size(IconSize::Small).color(Color::Muted))
                            .child(ui::TouchHighlight::new("calendar-mode-press"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.finish_task_before_navigation(cx) {
                                    this.mode_menu_open = true;
                                    window.focus(&this.focus_handle, cx);
                                    cx.notify();
                                }
                            })),
                    )
                    .when(self.mode_menu_open, |el| {
                        el.child(PopoverAttachment::new(Placement::BelowRight, self.render_mode_menu(cx)))
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .test_id(|| "calendar-more-button".to_owned())
                    .child(
                        IconButton::new("calendar-more", IconName::Ellipsis)
                            .size(TOUCH_TARGET)
                            .aria_label(strings.more)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.finish_task_before_navigation(cx) {
                                    this.more_menu = true;
                                    window.focus(&this.focus_handle, cx);
                                    cx.notify();
                                }
                            })),
                    )
                    .when(self.more_menu, |el| {
                        el.child(PopoverAttachment::new(Placement::BelowRight, self.render_more_menu(cx)))
                    })
                    .when_some(self.render_year_jump(cx), |el, jump| {
                        el.child(PopoverAttachment::new(Placement::BelowRight, jump))
                    }),
            )
    }

    fn render_day_picker(&self, month: NaiveDate, today: NaiveDate, cx: &mut Context<Self>) -> AnyElement {
        use desktop_common::month_calendar::{MonthGridConfig, WeekdayStyle, render_month_grid, render_weekday_row};

        let strings = i18n::t(cx);
        let mut grid = MonthGridConfig::single("calendar-pick", month, today);
        grid.selected = Some(if self.mode == CalendarMode::Agenda { self.agenda_start() } else { self.anchor });
        grid.debug_prefix = Some("calendar-pick");
        grid.cell_size = px(36.);
        grid.label_size = LabelSize::Default;
        let view = cx.entity().downgrade();
        let days = render_month_grid(&grid, cx, move |day, _, cx| {
            view.update(cx, |this, cx| {
                this.compact.day_picker = None;
                this.select_day(day, cx);
            })
            .ok();
        });
        let page = |id: &'static str, icon: IconName, delta: i32| {
            div().test_id(move || id.to_owned()).child(IconButton::new(id, icon).size(TOUCH_TARGET).icon_size(IconSize::Small).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.compact.day_picker = Some(calendar::add_months(month, delta));
                    cx.notify();
                }),
            ))
        };
        popover(cx)
            .test_id(|| "calendar-day-picker".to_owned())
            .w(px(340.))
            .p_2()
            .gap_1()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.compact.day_picker = None;
                cx.notify();
            }))
            .child(
                h_flex()
                    .child(
                        h_flex()
                            .id("calendar-pick-month")
                            .test_id(|| "calendar-pick-month".to_owned())
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h(TOUCH_TARGET)
                            .px_2()
                            .gap_1()
                            .rounded(px(8.))
                            .cursor_pointer()
                            .child(Label::new(calendar::month_title(month, strings)).weight(FontWeight::SEMIBOLD).truncate())
                            .child(Icon::new(IconName::ChevronDown).size(IconSize::XSmall).color(Color::Muted))
                            .child(ui::TouchHighlight::new("calendar-pick-month-press"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.compact.day_picker = None;
                                this.month_picker_open = Some(month.year());
                                cx.notify();
                            })),
                    )
                    .child(page("calendar-pick-previous", IconName::ChevronLeft, -1))
                    .child(page("calendar-pick-next", IconName::ChevronRight, 1)),
            )
            .child(render_weekday_row(strings, WeekdayStyle::Short, false, cx))
            .children(days)
            .into_any_element()
    }

    /// The all-day tasks over the hours, which scroll when a day has so many that no hour would show.
    pub(super) fn render_compact_all_day(&self, strip: AnyElement) -> AnyElement {
        div()
            .id("calendar-all-day-scroll")
            .test_id(|| "calendar-all-day-scroll".to_owned())
            .flex_none()
            .max_h(ALL_DAY_HEIGHT)
            .overflow_y_scroll()
            .child(strip)
            .into_any_element()
    }

    /// The view under the header, with the pages before and after it a swipe away.
    pub(super) fn render_compact_content(
        &mut self,
        today: NaiveDate,
        banner: Option<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pages = !matches!(self.mode, CalendarMode::Agenda | CalendarMode::Year);
        let turns = pages.then(|| page_turns("calendar-turn", Self::shift, window, cx));
        let transition = self.page_transition(window, cx);
        let strip = (self.mode == CalendarMode::Day).then(|| self.render_day_strip(today, window, cx));
        let content = match self.mode {
            CalendarMode::Agenda => self.render_compact_agenda(today, cx),
            CalendarMode::Year => self.render_year(today, window, cx).into_any_element(),
            CalendarMode::Month | CalendarMode::MultiWeek(_) => self.render_compact_month(today, window, cx),
            _ => self.render_week(today, window, cx),
        };
        let page = v_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .children(strip)
            .when(self.mode.is_timed() && self.mode != CalendarMode::Day, |el| el.child(self.render_weekday_names(cx)))
            .child(
                v_flex()
                    .relative()
                    .left(px(transition.dx))
                    .opacity(transition.opacity)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(content),
            )
            .children(turns.into_iter().flatten());
        v_flex().flex_1().min_h_0().w_full().children(banner).child(page).into_any_element()
    }

    fn render_weekday_names(&self, cx: &App) -> impl IntoElement + use<> {
        let strings = i18n::t(cx);
        h_flex()
            .flex_none()
            .h(px(22.))
            .pl(self.timeline_layout().gutter)
            .children(self.shown_days(cx).into_iter().map(|day| {
                div().flex_1().min_w_0().flex().justify_center().child(
                    Label::new(strings.weekdays_short[day.weekday().num_days_from_monday() as usize])
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                )
            }))
    }

    pub(super) fn render_compact_overlays(&self, today: NaiveDate, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let strings = i18n::t(cx);
        let mut overlays = Vec::new();
        if self.task_editor.is_none() && self.mode != CalendarMode::Year {
            overlays.push(
                div()
                    .absolute()
                    .right(FLOATING_MARGIN)
                    .bottom(FLOATING_MARGIN)
                    .child(
                        FloatingActionButton::new("calendar-floating-add", IconName::Plus, strings.add_task)
                            .on_click(cx.listener(|this, _, window, cx| this.open_task_editor(window, cx))),
                    )
                    .into_any_element(),
            );
        }
        if !self.shows_today(today, cx) {
            overlays.push(self.render_today_button(strings, cx));
        }
        if let Some(TaskEditor { view, .. }) = &self.task_editor {
            overlays.push(BottomSheet::new("calendar-task-editor-sheet", view.clone()).priority(0).into_any_element());
        } else if self.card.is_some() {
            let card = div()
                .test_id(|| "calendar-task-card".to_owned())
                .h(BottomSheet::content_height(window).min(CARD_SHEET_HEIGHT))
                .overflow_hidden()
                .child(self.detail.clone());
            overlays.push(self.sheet("calendar-task-sheet", card, Self::close_card, cx));
        } else if let Some(tab) = self.arrange {
            let close = |this: &mut Self, cx: &mut Context<Self>| {
                this.dismiss_compact_sheet(cx);
            };
            overlays.push(self.sheet("calendar-arrange-sheet", self.render_arrange(tab, window, cx), close, cx));
        } else if self.compact.filters_open {
            let close = |this: &mut Self, cx: &mut Context<Self>| {
                this.dismiss_compact_sheet(cx);
            };
            let filters = self.render_filters(cx).test_id(|| "calendar-filters".to_owned());
            overlays.push(self.sheet("calendar-filters-sheet", filters, close, cx));
        }
        overlays
    }

    fn sheet(
        &self,
        id: &'static str,
        content: impl IntoElement,
        close: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.entity().downgrade();
        BottomSheet::new(id, content)
            .priority(0)
            .on_dismiss(move |window, cx| {
                view.update(cx, |this, cx| {
                    close(this, cx);
                    window.focus(&this.focus_handle, cx);
                    window.dismiss_virtual_keyboard();
                })
                .ok();
            })
            .into_any_element()
    }

    fn render_today_button(&self, strings: &fern_i18n::Strings, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(FLOATING_MARGIN + (FloatingActionButton::SIZE - TOUCH_TARGET) / 2.)
            .flex()
            .justify_center()
            .child(
                h_flex()
                    .id("calendar-today")
                    .test_id(|| "calendar-today".to_owned())
                    .relative()
                    .occlude()
                    .h(TOUCH_TARGET)
                    .px_4()
                    .rounded_full()
                    .bg(colors.elevated_surface_background)
                    .border_1()
                    .border_color(colors.border)
                    .shadow_md()
                    .cursor_pointer()
                    .active(|style| style.opacity(0.85))
                    .child(Label::new(strings.today).weight(FontWeight::MEDIUM))
                    .on_click(cx.listener(|this, _, _, cx| this.go_to_today(cx))),
            )
            .into_any_element()
    }
}
