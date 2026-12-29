//! A compact window's days: rows with room for a finger under a day's heading, a month whose
//! tapped day lists its tasks below, and the week a day belongs to.

use chrono::{Datelike, NaiveDate};
use fern_core::{Id, Priority, Task};
use gpui::{FontWeight, ListScrollEvent, list};
use ui::prelude::*;
use ui::{FloatingActionButton, Placement, PopoverAttachment, adaptive::TOUCH_TARGET};

use crate::calendar;
use crate::i18n;
use crate::task_rows;

use super::compact::page_turns;
use super::month_grid::DayBuckets;
use super::{CalendarMode, CalendarView, EventBar};

const ROW_HEIGHT: f32 = 48.;
const MONTH_ROW: f32 = 50.;
const DOTS_PER_DAY: usize = 3;
/// Keeps the last row clear of the add button.
const LIST_END: Pixels = px(88.);

enum RowKind {
    Task { id: Id, priority: Priority, completed: bool, dismissed: bool, in_progress: bool, checklist: bool, note: bool },
    Deadline { id: Id },
    Event(EventBar),
    Countdown { id: Id, icon: Option<String>, kind: fern_core::CountdownKind, color: Hsla },
}

struct DayRow {
    title: String,
    time: Option<String>,
    repeats: bool,
    closed: bool,
    tint: Hsla,
    kind: RowKind,
}

impl CalendarView {
    fn task_day_row(&self, task: &Task, date: NaiveDate, cx: &App) -> DayRow {
        let strings = i18n::t(cx);
        let time = task.due_time.filter(|_| task.due_date == Some(date) || task.repeat.is_some()).map(|start| {
            let start = calendar::format_time(start, strings, cx);
            match task.end_time.filter(|_| task.end_date.is_none_or(|end| Some(end) == task.due_date)) {
                Some(end) => format!("{start} – {}", calendar::format_time(end, strings, cx)),
                None => start,
            }
        });
        DayRow {
            title: task.title.clone(),
            time,
            repeats: task.repeat.is_some(),
            closed: task.is_closed(),
            tint: self.task_tint(task, cx.theme()),
            kind: RowKind::Task {
                id: task.id,
                priority: task.priority,
                completed: task.is_completed(),
                dismissed: task.is_wont_do(),
                in_progress: task.is_in_progress(),
                checklist: task.checklist.is_some(),
                note: task.kind == fern_core::Kind::Note,
            },
        }
    }

    fn deadline_day_row(&self, id: Id, title: String, closed: bool, date: NaiveDate, today: NaiveDate, cx: &App) -> DayRow {
        let theme = cx.theme();
        let tint = match date.cmp(&today) {
            _ if closed => theme.colors().text_muted,
            std::cmp::Ordering::Less => theme.status().error,
            std::cmp::Ordering::Equal => theme.status().warning,
            std::cmp::Ordering::Greater => theme.colors().text_muted,
        };
        let time = Some(i18n::t(cx).deadline.to_owned());
        DayRow { title, time, repeats: false, closed, tint, kind: RowKind::Deadline { id } }
    }

    fn event_day_row(&self, event: EventBar, date: NaiveDate, cx: &App) -> DayRow {
        let strings = i18n::t(cx);
        DayRow {
            title: event.title.clone(),
            time: event.start_time.filter(|_| event.start == date).map(|time| calendar::format_time(time, strings, cx)),
            repeats: event.recurring,
            closed: false,
            tint: event.color,
            kind: RowKind::Event(event),
        }
    }

    fn countdown_day_row(&self, id: Id, title: String, icon: Option<String>, kind: fern_core::CountdownKind, color: Option<&str>, cx: &App) -> DayRow {
        let color = crate::countdown_view::countdown_color(color, cx);
        let kind = RowKind::Countdown { id, icon, kind, color };
        DayRow { title, time: None, repeats: false, closed: false, tint: cx.theme().status().warning, kind }
    }

    fn agenda_day_row(&self, item: &fern_core::agenda::AgendaItem, date: NaiveDate, today: NaiveDate, cx: &App) -> Option<DayRow> {
        let title = item.title.clone();
        if item.countdown {
            let kind = item.kind.unwrap_or_default();
            return Some(self.countdown_day_row(item.task, title, item.icon.clone(), kind, item.color.as_deref(), cx));
        }
        if item.is_deadline {
            return Some(self.deadline_day_row(item.task, title, false, date, today, cx));
        }
        let task = self.tasks.iter().find(|task| task.id == item.task)?;
        Some(self.task_day_row(task, date, cx))
    }

    fn render_day_row(&self, row: DayRow, date: NaiveDate, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let DayRow { title, time, repeats, closed, tint, kind } = row;
        let title = if title.trim().is_empty() { strings.untitled.to_owned() } else { title };
        let id = SharedString::from(match &kind {
            RowKind::Task { id, .. } => format!("calendar-row-{date}-{id}"),
            RowKind::Deadline { id } => format!("calendar-row-{date}-{id}-deadline"),
            RowKind::Event(event) => format!("calendar-row-{date}-{}-{}", event.key, event.start),
            RowKind::Countdown { id, .. } => format!("calendar-row-{date}-{id}-countdown"),
        });
        let marker = match &kind {
            RowKind::Task { note: true, .. } => {
                Icon::new(IconName::FileText).size(IconSize::Small).color(Color::IconMuted).into_any_element()
            }
            RowKind::Task { id: task, priority, completed, dismissed, in_progress, checklist, .. } => {
                let (task, open) = (*task, !completed && !dismissed);
                let check = SharedString::from(format!("calendar-check-{date}-{task}"));
                div()
                    .test_id(|| check.to_string())
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        Checkbox::new(check)
                            .size(px(18.))
                            .toggle_state(*completed)
                            .dismissed(*dismissed)
                            .in_progress(*in_progress)
                            .lines(*checklist)
                            .tint(task_rows::priority_color(*priority, &theme))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle_task_completed(task, open, cx);
                            })),
                    )
                    .into_any_element()
            }
            RowKind::Deadline { .. } => Icon::new(IconName::Target).size(IconSize::Small).color(tint).into_any_element(),
            RowKind::Event(_) => div().size(px(10.)).rounded_full().bg(tint).into_any_element(),
            RowKind::Countdown { icon: Some(icon), .. } => div().text_size(px(14.)).child(icon.clone()).into_any_element(),
            RowKind::Countdown { kind, color, .. } => {
                Icon::new(crate::countdown_view::kind_icon(*kind)).size(IconSize::Small).color(*color).into_any_element()
            }
        };
        let card = match &kind {
            RowKind::Event(event) if self.open_event.as_ref() == Some(&(event.key.clone(), event.start)) => {
                Some(self.render_event_card(event, cx))
            }
            RowKind::Countdown { id, .. } if self.open_countdown == Some((date, *id)) => self
                .countdowns
                .iter()
                .find(|countdown| countdown.id == *id)
                .map(|countdown| self.render_countdown_card(countdown, date, cx)),
            _ => None,
        };
        let menu_task = match &kind {
            RowKind::Task { id, .. } | RowKind::Deadline { id } => Some(*id),
            _ => None,
        };
        let press = SharedString::from(format!("{id}-press"));
        let selector = id.to_string();
        h_flex()
            .id(id)
            .test_id(move || selector)
            .relative()
            .w_full()
            .min_h(px(ROW_HEIGHT))
            .py_1()
            .pr_3()
            .rounded(px(8.))
            .border_l_3()
            .border_color(tint.opacity(if closed { 0.4 } else { 1. }))
            .bg(tint.opacity(if closed { 0.05 } else { 0.1 }))
            .cursor_pointer()
            .child(ui::TouchHighlight::new(press))
            .child(div().w(px(42.)).flex_none().flex().justify_center().child(marker))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_clamp(2)
                    .when(closed, |el| el.line_through())
                    .child(Label::new(title).color(if closed { Color::Muted } else { Color::Default })),
            )
            .when(repeats, |el| {
                el.child(div().flex_none().pl_2().child(Icon::new(IconName::Repeat).size(IconSize::XSmall).color(Color::Muted)))
            })
            .when_some(time, |el, time| {
                el.child(div().flex_none().pl_2().child(Label::new(time).size(LabelSize::Small).color(Color::Muted)))
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                match &kind {
                    RowKind::Task { id, .. } | RowKind::Deadline { id } => this.open_card(*id, date, cx),
                    RowKind::Event(event) => this.open_event = Some((event.key.clone(), event.start)),
                    RowKind::Countdown { id, .. } => this.open_countdown = Some((date, *id)),
                }
                window.focus(&this.focus_handle, cx);
                cx.notify();
            }))
            .when_some(menu_task, |el, task| {
                el.on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        this.open_context(task, event.position, cx);
                        window.focus(&this.focus_handle, cx);
                    }),
                )
            })
            .when_some(card, |el, card| el.child(PopoverAttachment::new(Placement::BelowRight, card)))
            .into_any_element()
    }

    pub(super) fn render_compact_agenda(&mut self, today: NaiveDate, cx: &mut Context<Self>) -> AnyElement {
        let start = self.agenda_start();
        let days: Vec<_> = self.agenda_days(today, cx).into_iter().collect();
        let state = &self.compact.agenda;
        if self.compact.agenda_start != Some(start) {
            state.reset(days.len());
            self.compact.agenda_start = Some(start);
            self.compact.agenda_scrolled_to = None;
        } else if state.item_count() != days.len() {
            let place = state.logical_scroll_top();
            state.reset(days.len());
            if place.item_ix < days.len() {
                state.scroll_to(place);
            }
        }
        if days.is_empty() {
            return div()
                .pt_10()
                .child(EmptyState::new(IconName::CalendarCheck, i18n::t(cx).no_tasks_scheduled))
                .into_any_element();
        }
        let dates: Vec<_> = days.iter().map(|(date, _)| *date).collect();
        state.set_scroll_handler(cx.listener(move |this, event: &ListScrollEvent, _, cx| {
            let first = event.visible_range.start;
            let scrolled_to = dates.get(first).copied().filter(|_| first > 0);
            if this.compact.agenda_scrolled_to != scrolled_to {
                this.compact.agenda_scrolled_to = scrolled_to;
                cx.notify();
            }
        }));
        let last = days.len() - 1;
        let render = cx.processor(move |this: &mut Self, index: usize, _, cx| {
            let Some((date, (items, events))) = days.get(index) else { return div().into_any_element() };
            let mut rows: Vec<AnyElement> = Vec::new();
            for item in items {
                if let Some(row) = this.agenda_day_row(item, *date, today, cx) {
                    rows.push(this.render_day_row(row, *date, cx));
                }
            }
            for event in events {
                rows.push(this.render_day_row(this.event_day_row(event.clone(), *date, cx), *date, cx));
            }
            v_flex()
                .w_full()
                .px_4()
                .pt_1()
                .pb_3()
                .gap(px(6.))
                .when(index == last, |el| el.pb(LIST_END))
                .child(this.render_day_heading(*date, today, cx))
                .when(rows.is_empty(), |el| el.child(this.render_free_day(*date == today, cx)))
                .children(rows)
                .into_any_element()
        });
        list(self.compact.agenda.clone(), render).size_full().into_any_element()
    }

    fn render_day_heading(&self, date: NaiveDate, today: NaiveDate, cx: &App) -> impl IntoElement + use<> {
        let strings = i18n::t(cx);
        let near = match (date - today).num_days() {
            0 => Some(strings.today),
            1 => Some(strings.tomorrow),
            _ => None,
        };
        h_flex()
            .test_id(|| format!("calendar-heading-{date}"))
            .h(px(36.))
            .gap_2()
            .when_some(near, |el, near| {
                let color = if date == today { Color::Accent } else { Color::Default };
                el.child(Label::new(near).weight(FontWeight::SEMIBOLD).color(color))
            })
            .child(
                Label::new(task_rows::card_due_label(date, None, today, strings, cx))
                    .weight(if near.is_some() { FontWeight::NORMAL } else { FontWeight::SEMIBOLD })
                    .color(if near.is_some() { Color::Muted } else { Color::Default })
                    .truncate(),
            )
    }

    fn render_free_day(&self, is_today: bool, cx: &App) -> impl IntoElement + use<> {
        let strings = i18n::t(cx);
        let message = if is_today { strings.no_tasks_today } else { strings.no_tasks_scheduled };
        h_flex().min_h(px(ROW_HEIGHT)).child(Label::new(message).color(Color::Muted))
    }

    pub(super) fn render_compact_month(&self, today: NaiveDate, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let strings = i18n::t(cx);
        let selected = self.new_task_day(today, cx);
        let weeks = self.month_grid_weeks(cx);
        let buckets = weeks
            .first()
            .zip(weeks.last())
            .map(|(first, last)| self.bucket_range(first[0], last[6], today, cx));
        let names = calendar::weekday_labels(&strings.weekdays_short, cx).into_iter().zip(calendar::week_of(self.anchor, cx));
        let grid = v_flex()
            .flex_none()
            .px_2()
            .pb_2()
            .border_b_1()
            .border_color(colors.border_variant)
            .child(h_flex().h(px(22.)).children(names.filter(|(_, day)| self.options.shows_day(*day)).map(|(name, _)| {
                div().flex_1().flex().justify_center().child(Label::new(name).size(LabelSize::XSmall).color(Color::Muted))
            })))
            .children(weeks.into_iter().map(|week| {
                h_flex().children(week.into_iter().filter(|day| self.options.shows_day(*day)).map(|day| {
                    let outside = self.mode == CalendarMode::Month && day.month() != self.month.month();
                    let dots = buckets.as_ref().map(|buckets| self.day_dots(buckets, day, today, cx)).unwrap_or_default();
                    div()
                        .id(SharedString::from(format!("calendar-day-{day}")))
                        .test_id(|| format!("calendar-day-{day}"))
                        .flex_1()
                        .min_w_0()
                        .h(px(MONTH_ROW))
                        .cursor_pointer()
                        .child(self.day_mark(day, day == selected, day == today, outside, dots, cx))
                        .on_click(cx.listener(move |this, _, _, cx| this.select_day(day, cx)))
                }))
            }));
        let mut rows = Vec::new();
        if let Some(buckets) = &buckets {
            let mut tasks = buckets.tasks.get(&selected).cloned().unwrap_or_default();
            tasks.sort_by_key(|task| (task.due_time.is_some(), task.due_time));
            for task in tasks {
                rows.push(self.render_day_row(self.task_day_row(task, selected, cx), selected, cx));
            }
            for task in buckets.deadlines.get(&selected).into_iter().flatten() {
                let row = self.deadline_day_row(task.id, task.title.clone(), task.is_closed(), selected, today, cx);
                rows.push(self.render_day_row(row, selected, cx));
            }
            for event in buckets.events.get(&selected).into_iter().flatten() {
                rows.push(self.render_day_row(self.event_day_row(event.clone(), selected, cx), selected, cx));
            }
            for countdown in buckets.countdowns.get(&selected).into_iter().flatten() {
                let row = self.countdown_day_row(
                    countdown.id,
                    countdown.name.clone(),
                    countdown.icon.clone(),
                    countdown.kind,
                    countdown.color.as_deref(),
                    cx,
                );
                rows.push(self.render_day_row(row, selected, cx));
            }
            let habits = buckets.habits.get(&selected).map(Vec::as_slice).unwrap_or_default();
            let focus = buckets.focus.get(&selected).map(Vec::as_slice).unwrap_or_default();
            rows.extend(self.render_day_extras_from(selected, today, habits, focus, &[], ROW_HEIGHT, cx));
        }
        let turns = page_turns("calendar-turn-day", Self::shift_selected_day, window, cx);
        v_flex()
            .size_full()
            .child(grid)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        v_flex()
                            .id(SharedString::from(format!("calendar-day-list-{selected}")))
                            .test_id(|| "calendar-day-list".to_owned())
                            .size_full()
                            .overflow_y_scroll()
                            .px_4()
                            .pt_1()
                            .pb(LIST_END)
                            .gap(px(6.))
                            .child(self.render_day_heading(selected, today, cx))
                            .when(rows.is_empty(), |el| el.child(self.render_free_day(selected == today, cx)))
                            .children(rows),
                    )
                    .children(turns),
            )
            .into_any_element()
    }

    fn day_dots(&self, buckets: &DayBuckets<'_>, day: NaiveDate, today: NaiveDate, cx: &App) -> Vec<Hsla> {
        let theme = cx.theme();
        let tasks = buckets.tasks.get(&day).into_iter().flatten().map(|task| {
            self.task_tint(task, theme).opacity(if task.is_closed() { 0.35 } else { 1. })
        });
        let deadline = if day < today { theme.status().error } else { theme.status().warning };
        let deadlines = buckets.deadlines.get(&day).into_iter().flatten().map(|_| deadline);
        let events = buckets.events.get(&day).into_iter().flatten().map(|event| event.color);
        let countdowns = buckets.countdowns.get(&day).into_iter().flatten().map(|_| theme.status().warning);
        tasks.chain(deadlines).chain(events).chain(countdowns).take(DOTS_PER_DAY).collect()
    }

    fn day_mark(&self, day: NaiveDate, selected: bool, is_today: bool, outside: bool, dots: Vec<Hsla>, cx: &App) -> impl IntoElement + use<> {
        let colors = cx.theme().colors();
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(3.))
            .child(
                div()
                    .size(px(32.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(selected, |el| el.bg(colors.accent))
                    .child(
                        Label::new(day.day().to_string())
                            .centered()
                            .weight(if is_today || selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .color(if selected {
                                Color::OnAccent
                            } else if is_today {
                                Color::Accent
                            } else if outside {
                                Color::Placeholder
                            } else {
                                Color::Default
                            }),
                    ),
            )
            .child(h_flex().h(px(5.)).gap(px(3.)).children(
                dots.into_iter().map(|color| div().size(px(5.)).rounded_full().bg(if outside { color.opacity(0.4) } else { color })),
            ))
    }

    fn shift_selected_day(&mut self, delta: i32, cx: &mut Context<Self>) {
        let from = self.new_task_day(chrono::Local::now().date_naive(), cx);
        let next = (1..=7)
            .map(|step| from + chrono::Duration::days((step * delta).into()))
            .find(|day| self.options.shows_day(*day));
        if let Some(day) = next {
            self.select_day(day, cx);
        }
    }

    fn shift_week(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.select_day(self.anchor + chrono::Duration::weeks(delta.into()), cx);
    }

    pub(super) fn render_day_strip(&self, today: NaiveDate, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let strings = i18n::t(cx);
        let week = calendar::week_of(self.anchor, cx);
        let turns = page_turns("calendar-turn-week", Self::shift_week, window, cx);
        h_flex()
            .relative()
            .flex_none()
            .px_2()
            .pb_1()
            .border_b_1()
            .border_color(cx.theme().colors().border_variant)
            .children(week.map(|day| {
                let busy = self.sidebar_busy_days.contains(&day);
                let dots = if busy { vec![cx.theme().colors().accent] } else { Vec::new() };
                v_flex()
                    .id(SharedString::from(format!("calendar-strip-{day}")))
                    .test_id(|| format!("calendar-strip-{day}"))
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .cursor_pointer()
                    .child(
                        Label::new(strings.weekdays_short[day.weekday().num_days_from_monday() as usize])
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(div().h(TOUCH_TARGET).child(self.day_mark(day, day == self.anchor, day == today, false, dots, cx)))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_day(day, cx)))
            }))
            .children(turns)
    }

    pub(super) fn floating_clearance(&self) -> Pixels {
        if self.is_compact() { FloatingActionButton::SIZE + px(32.) } else { px(16.) }
    }
}
