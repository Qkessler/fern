use super::*;
use fern_core::Priority;
use gpui::{Entity, PlatformInput, Point, TestAppContext, TouchEvent, TouchId, TouchPhase, VisualTestContext};
use ui::adaptive::{InputMode, TOUCH_TARGET};

const PHONE: (f32, f32) = (390., 700.);
const TABLET: (f32, f32) = (820., 1100.);
const DESKTOP: (f32, f32) = (1280., 800.);

struct Screen<'a> {
    view: Entity<CalendarView>,
    store: Rc<Store>,
    today: NaiveDate,
    cx: &'a mut VisualTestContext,
}

struct Root(Entity<CalendarView>);

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(crate::touch::track_input(window, cx)).child(self.0.clone())
    }
}

fn screen(size: (f32, f32), input: InputMode, cx: &mut TestAppContext) -> Screen<'_> {
    let store = Rc::new(Store::open_in_memory().unwrap());
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.set_reduce_motion(true);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
        input.set(cx);
    });
    let cx = cx.add_empty_window();
    cx.simulate_resize(gpui::size(px(size.0), px(size.1)));
    let view = cx.update(|window, cx| {
        let store = store.clone();
        let view = cx.new(|cx| CalendarView::new(store, window, cx));
        window.replace_root(cx, |_, _| Root(view.clone()));
        view
    });
    cx.run_until_parked();
    Screen { view, store, today: Local::now().date_naive(), cx }
}

impl Screen<'_> {
    fn add(&mut self, title: &str, day: NaiveDate, time: Option<NaiveTime>) -> Id {
        let task = self.store.add_task(title).unwrap();
        self.store.set_due(task.id, Some(day), time).unwrap();
        self.update(|view, _, cx| view.reload(cx));
        task.id
    }

    fn resize(&mut self, (width, height): (f32, f32)) {
        self.cx.simulate_resize(gpui::size(px(width), px(height)));
        self.cx.run_until_parked();
    }

    fn update<R>(&mut self, change: impl FnOnce(&mut CalendarView, &mut Window, &mut Context<CalendarView>) -> R) -> R {
        let view = self.view.clone();
        let result = self.cx.update(|window, cx| view.update(cx, |view, cx| change(view, window, cx)));
        self.cx.run_until_parked();
        result
    }

    fn mode(&mut self) -> CalendarMode {
        self.update(|view, _, _| view.mode)
    }

    fn set_mode(&mut self, mode: CalendarMode) {
        self.update(|view, _, cx| view.set_mode(mode, cx));
    }

    fn find(&mut self, selector: &str) -> Option<gpui::Bounds<Pixels>> {
        self.cx.debug_bounds(selector.to_owned().leak())
    }

    fn bounds(&mut self, selector: &str) -> gpui::Bounds<Pixels> {
        self.find(selector).unwrap_or_else(|| panic!("{selector} is not shown"))
    }

    fn touch(&mut self, phase: TouchPhase, position: Point<Pixels>) {
        self.cx.update(|window, cx| {
            let touch = TouchEvent { id: TouchId(1), phase, position, ..Default::default() };
            window.dispatch_event(PlatformInput::Touch(touch), cx);
        });
        self.cx.run_until_parked();
    }

    fn tap_at(&mut self, position: Point<Pixels>) {
        self.touch(TouchPhase::Started, position);
        self.touch(TouchPhase::Ended, position);
    }

    fn tap(&mut self, selector: &str) {
        let position = self.bounds(selector).center();
        self.tap_at(position);
    }

    fn hold(&mut self, selector: &str) {
        let position = self.bounds(selector).center();
        self.touch(TouchPhase::Started, position);
        self.cx.executor().advance_clock(std::time::Duration::from_millis(600));
        self.cx.run_until_parked();
        self.touch(TouchPhase::Ended, position);
    }

    fn swipe(&mut self, selector: &str, distance: f32) {
        let start = self.bounds(selector).center();
        self.touch(TouchPhase::Started, start);
        for step in 1..=5 {
            self.touch(TouchPhase::Moved, start + gpui::point(px(distance * step as f32 / 5.), px(0.)));
        }
        self.touch(TouchPhase::Ended, start + gpui::point(px(distance), px(0.)));
    }

    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    fn due(&self, task: Id) -> (Option<NaiveDate>, Option<NaiveTime>) {
        let task = self.store.task(task).unwrap().unwrap();
        (task.due_date, task.due_time)
    }

    fn only_task(&self) -> Task {
        let mut tasks = self.store.tasks().unwrap();
        assert_eq!(tasks.len(), 1);
        tasks.remove(0)
    }
}

fn day_after(day: NaiveDate, days: i64) -> NaiveDate {
    day + chrono::Duration::days(days)
}

fn within_week(today: NaiveDate) -> NaiveDate {
    if today.day() > 20 { day_after(today, -7) } else { day_after(today, 7) }
}

fn at(hour: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(hour, 0, 0).unwrap()
}

#[gpui::test]
fn a_phone_opens_on_the_agenda_and_wider_windows_on_the_month(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    assert_eq!(phone.mode(), CalendarMode::Agenda);
    phone.resize(DESKTOP);
    assert_eq!(phone.mode(), CalendarMode::Agenda);
}

#[gpui::test]
fn a_desktop_keeps_its_month_when_it_gets_narrow(cx: &mut TestAppContext) {
    let mut desktop = screen(DESKTOP, InputMode::Mouse, cx);
    assert_eq!(desktop.mode(), CalendarMode::Month);
    desktop.resize(PHONE);
    assert_eq!(desktop.mode(), CalendarMode::Month);
    assert!(desktop.find("calendar-floating-add").is_some());
    desktop.resize(DESKTOP);
    assert!(desktop.find("calendar-floating-add").is_none());
    assert!(desktop.find("calendar-add-frame").is_some());
}

#[gpui::test]
fn everything_a_finger_hits_on_a_phone_is_large_enough(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    let today = phone.today;
    let task = phone.add("Water the plants", today, None);
    let row = format!("calendar-row-{today}-{task}");
    for control in ["calendar-month-title", "calendar-mode-button", "calendar-more-button", "calendar-floating-add", &row] {
        let size = phone.bounds(control).size;
        assert!(size.width >= TOUCH_TARGET && size.height >= TOUCH_TARGET, "{control}: {size:?}");
    }
    phone.set_mode(CalendarMode::Month);
    assert!(phone.bounds(&format!("calendar-day-{today}")).size.height >= TOUCH_TARGET);
    phone.set_mode(CalendarMode::Day);
    assert!(phone.bounds(&format!("calendar-strip-{today}")).size.height >= TOUCH_TARGET);
}

#[gpui::test]
fn the_picker_leads_the_agenda_to_a_day_and_today_leads_back(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    let today = phone.today;
    assert!(phone.find("calendar-today").is_none());
    phone.tap("calendar-month-title");
    assert!(phone.find("bottom-sheet").is_some());
    let day = within_week(today);
    phone.tap(&format!("calendar-pick-day-{day}"));
    assert!(phone.find("bottom-sheet").is_none());
    assert_eq!(phone.update(|view, _, _| view.agenda_start()), day);
    phone.tap("calendar-today");
    assert_eq!(phone.update(|view, _, _| view.agenda_start()), today);
}

#[gpui::test]
fn the_picker_leads_to_another_month(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    phone.tap("calendar-month-title");
    phone.tap("calendar-pick-month");
    let year = phone.today.year();
    phone.tap(&format!("calendar-month-pick-{year}-3"));
    assert!(phone.find("bottom-sheet").is_none());
    assert_eq!(phone.update(|view, _, _| view.month), NaiveDate::from_ymd_opt(year, 3, 1).unwrap());
}

#[gpui::test]
fn a_task_is_ticked_off_or_opened_over_the_calendar(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    let today = phone.today;
    let task = phone.add("Water the plants", today, None);
    phone.tap(&format!("calendar-row-{today}-{task}"));
    assert!(phone.find("calendar-task-card").is_some());
    assert!(phone.find("bottom-sheet").is_some());
    phone.tap_at(gpui::point(px(200.), px(20.)));
    assert!(phone.find("calendar-task-card").is_none());

    phone.tap(&format!("calendar-check-{today}-{task}"));
    assert!(phone.store.task(task).unwrap().unwrap().is_completed());
    assert!(phone.find("calendar-task-card").is_none());
}

#[gpui::test]
fn a_task_moves_to_another_day_without_dragging(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    let (today, day) = (phone.today, within_week(phone.today));
    let task = phone.add("Water the plants", today, None);
    phone.tap(&format!("calendar-row-{today}-{task}"));
    phone.tap("task-detail-due-date");
    phone.tap(&format!("due-day-{day}"));
    phone.tap("due-popup-ok");
    assert_eq!(phone.due(task).0, Some(day));
    assert!(phone.find("calendar-task-card").is_some());
}

#[gpui::test]
fn the_menus_date_picker_stays_in_the_calendar(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    let today = phone.today;
    let task = phone.add("Water the plants", today, None);
    phone.hold(&format!("calendar-row-{today}-{task}"));
    assert!(phone.find("bottom-sheet").is_some());
    assert!(phone.find("calendar-task-card").is_none());
    phone.tap("task-menu-date-3");
    assert!(phone.find("due-popup-ok").is_some());
    assert!(phone.update(|view, window, cx| view.try_dismiss_transient(window, cx)));
    assert!(phone.find("due-popup-ok").is_none());
    assert!(phone.find("calendar-task-card").is_some());
    assert!(phone.update(|view, window, cx| view.try_dismiss_transient(window, cx)));
    assert!(phone.find("calendar-task-card").is_none());
}

#[gpui::test]
fn the_add_button_makes_a_task_on_the_tapped_day(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    phone.set_mode(CalendarMode::Month);
    let day = within_week(phone.today);
    phone.tap(&format!("calendar-day-{day}"));
    phone.tap("calendar-floating-add");
    assert!(phone.find("calendar-task-editor").is_some());
    phone.type_text("Buy oat milk");
    phone.tap("calendar-task-editor-add");
    assert!(phone.find("calendar-task-editor").is_none());
    let task = phone.only_task();
    assert_eq!((task.title.as_str(), task.due_date), ("Buy oat milk", Some(day)));
    assert!(phone.find(&format!("calendar-row-{day}-{}", task.id)).is_some());
}

#[gpui::test]
fn a_tapped_hour_starts_a_task_there_and_a_typed_time_wins(cx: &mut TestAppContext) {
    for (text, hour) in [("Call the bank", 10), ("Call the bank 3pm", 15)] {
        let mut phone = screen(PHONE, InputMode::Touch, cx);
        let today = phone.today;
        phone.set_mode(CalendarMode::Day);
        let column = phone.bounds(&format!("week-day-{today}"));
        phone.tap_at(gpui::point(column.center().x, column.top() + px(week_axis::offset(at(10)) + 20.)));
        phone.type_text(text);
        phone.tap("calendar-task-editor-add");
        let task = phone.only_task();
        assert_eq!((task.title.as_str(), task.due_date, task.due_time), ("Call the bank", Some(today), Some(at(hour))));
    }
}

#[gpui::test]
fn pages_turn_with_a_swipe(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    let today = phone.today;
    phone.set_mode(CalendarMode::Month);
    let month = phone.update(|view, _, _| view.month);
    phone.swipe(&format!("calendar-day-{today}"), -150.);
    assert_eq!(phone.update(|view, _, _| view.month), calendar::add_months(month, 1));
    phone.tap("calendar-today");
    phone.swipe("calendar-day-list", -150.);
    assert_eq!(phone.update(|view, _, _| view.selected_day), Some(day_after(today, 1)));

    phone.tap("calendar-today");
    phone.set_mode(CalendarMode::Day);
    phone.swipe(&format!("week-day-{today}"), 150.);
    assert_eq!(phone.update(|view, _, _| view.anchor), day_after(today, -1));
    phone.swipe(&format!("calendar-strip-{}", day_after(today, -1)), -150.);
    assert_eq!(phone.update(|view, _, _| view.anchor), day_after(today, 6));
}

#[gpui::test]
fn a_week_opens_a_day_and_going_back_returns_to_it(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    phone.set_mode(CalendarMode::Week);
    let today = phone.today;
    let columns = phone.update(|view, _, cx| view.shown_days(cx));
    assert_eq!(columns.len(), 7);
    for day in columns {
        let column = phone.bounds(&format!("week-day-{day}"));
        assert!(column.right() <= px(PHONE.0) && column.size.width >= TOUCH_TARGET, "{column:?}");
    }
    assert!(!phone.update(|view, _, cx| view.go_back(cx)));
    phone.tap(&format!("calendar-day-header-{today}"));
    assert_eq!(phone.mode(), CalendarMode::Day);
    assert!(phone.update(|view, _, cx| view.go_back(cx)));
    assert_eq!(phone.mode(), CalendarMode::Week);
}

#[gpui::test]
fn going_back_returns_to_the_same_three_days_and_to_the_year(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    phone.set_mode(CalendarMode::MultiDay(3));
    let shown = phone.update(|view, _, cx| view.shown_days(cx));
    phone.tap(&format!("calendar-day-header-{}", shown[2]));
    assert_eq!(phone.mode(), CalendarMode::Day);
    assert!(phone.update(|view, _, cx| view.go_back(cx)));
    assert_eq!(phone.update(|view, _, cx| view.shown_days(cx)), shown);

    phone.set_mode(CalendarMode::Year);
    let today = phone.today;
    phone.tap(&format!("year-date-{}-{today}", calendar::month_start(today)));
    assert_eq!(phone.mode(), CalendarMode::Month);
    assert!(phone.update(|view, _, cx| view.go_back(cx)));
    assert_eq!(phone.mode(), CalendarMode::Year);
}

#[gpui::test]
fn going_back_from_the_next_month_returns_to_the_same_three_days(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    phone.set_mode(CalendarMode::MultiDay(3));
    phone.update(|view, _, cx| view.select_day(NaiveDate::from_ymd_opt(2026, 3, 30).unwrap(), cx));
    let shown = phone.update(|view, _, cx| view.shown_days(cx));
    phone.tap("calendar-day-header-2026-04-01");
    assert!(phone.update(|view, _, cx| view.go_back(cx)));
    assert_eq!(phone.update(|view, _, cx| view.shown_days(cx)), shown);
}

#[gpui::test]
fn the_agenda_leads_back_to_today_after_scrolling(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    for days in 0..40 {
        let task = phone.store.add_task(&format!("Task {days}")).unwrap().id;
        phone.store.set_due(task, Some(day_after(phone.today, days)), None).unwrap();
    }
    phone.update(|view, _, cx| view.reload(cx));
    assert!(phone.find("calendar-today").is_none());
    let list = gpui::point(px(200.), px(600.));
    phone.touch(TouchPhase::Started, list);
    for step in 1..=10 {
        phone.touch(TouchPhase::Moved, list - gpui::point(px(0.), px(50. * step as f32)));
    }
    phone.touch(TouchPhase::Ended, list - gpui::point(px(0.), px(500.)));
    assert!(phone.find(&format!("calendar-heading-{}", phone.today)).is_none());
    phone.tap_at(list);
    phone.tap("calendar-today");
    phone.bounds(&format!("calendar-heading-{}", phone.today));
    assert!(phone.find("calendar-today").is_none());
}

#[gpui::test]
fn many_all_day_tasks_leave_room_for_the_hours(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    for index in 0..20 {
        let task = phone.store.add_task(&format!("Task {index}")).unwrap().id;
        phone.store.set_due(task, Some(phone.today), None).unwrap();
    }
    phone.update(|view, _, cx| view.reload(cx));
    phone.set_mode(CalendarMode::Day);
    let strip = phone.bounds("calendar-all-day-scroll");
    assert!(strip.size.height <= px(200.), "{strip:?}");
}

#[gpui::test]
fn swiping_through_days_skips_a_hidden_weekend(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    let options = fern_core::CalendarOptions { show_weekends: false, ..Default::default() };
    phone.store.save_calendar_options(&options).unwrap();
    phone.update(|view, _, cx| view.reload(cx));
    phone.set_mode(CalendarMode::Month);
    let friday = calendar::month_start(phone.today) + chrono::Duration::days(7);
    let friday = (0..7).map(|days| day_after(friday, days)).find(|day| day.weekday() == chrono::Weekday::Fri).unwrap();
    phone.update(|view, _, cx| view.select_day(friday, cx));
    phone.swipe("calendar-day-list", -150.);
    assert_eq!(phone.update(|view, _, _| view.selected_day), Some(day_after(friday, 3)));
    phone.swipe("calendar-day-list", 150.);
    assert_eq!(phone.update(|view, _, _| view.selected_day), Some(friday));
}

#[gpui::test]
fn an_undated_task_gets_its_date_from_a_tap(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    let task = phone.store.add_task("Learn to juggle").unwrap().id;
    phone.update(|view, _, cx| view.reload(cx));
    phone.tap("calendar-more-button");
    phone.tap("calendar-arrange");
    phone.tap(&format!("arrange-task-{task}"));
    let day = within_week(phone.today);
    phone.tap(&format!("due-day-{day}"));
    phone.tap("due-popup-ok");
    assert_eq!(phone.due(task).0, Some(day));
    assert!(phone.update(|view, window, cx| view.try_dismiss_transient(window, cx)));
    assert!(phone.find("calendar-arrange").is_some());
    assert!(phone.update(|view, window, cx| view.try_dismiss_transient(window, cx)));
    assert!(phone.find("calendar-arrange").is_none());
}

#[gpui::test]
fn the_filters_open_as_a_sheet(cx: &mut TestAppContext) {
    let mut phone = screen(PHONE, InputMode::Touch, cx);
    phone.tap("calendar-more-button");
    phone.tap("calendar-filters");
    assert!(phone.find("calendar-sidebar").is_none());
    phone.tap("calendar-filter-inbox");
    assert!(!phone.update(|view, _, _| view.filter.all));
    phone.tap_at(gpui::point(px(200.), px(20.)));
    assert!(phone.find("calendar-filters").is_none());
}

#[gpui::test]
fn long_titles_never_widen_a_week_of_the_month(cx: &mut TestAppContext) {
    let mut tablet = screen(TABLET, InputMode::Touch, cx);
    let today = tablet.today;
    tablet.add("Prepare the quarterly review with everybody who took part in it last year", today, None);
    let week = tablet.update(|_, _, cx| calendar::week_of(today, cx));
    for day in week {
        let cell = tablet.bounds(&format!("calendar-day-{day}"));
        assert!(cell.right() <= px(TABLET.0) + px(1.), "{day}: {cell:?}");
        assert!((cell.size.width - px(TABLET.0 / 7.)).abs() < px(2.), "{day}: {cell:?}");
    }
}

#[gpui::test]
fn a_finger_on_a_tablet_opens_a_task_instead_of_ticking_it_off(cx: &mut TestAppContext) {
    let mut tablet = screen(TABLET, InputMode::Touch, cx);
    let today = tablet.today;
    let task = tablet.add("Water the plants", today, None);
    tablet.store.set_priority(task, Priority::High).unwrap();
    tablet.tap(&format!("calendar-task-checkbox-{task}"));
    assert!(!tablet.store.task(task).unwrap().unwrap().is_completed());
    assert!(tablet.find("calendar-task-card").is_some());
    assert!(tablet.find("bottom-sheet").is_none());
}

#[gpui::test]
fn the_month_ends_inside_every_window(cx: &mut TestAppContext) {
    for (window, input) in [((820., 1180.), InputMode::Touch), (DESKTOP, InputMode::Mouse)] {
        let mut wide = screen(window, input, cx);
        wide.set_mode(CalendarMode::Month);
        let today = wide.today;
        for day in wide.update(|_, _, cx| calendar::week_of(today, cx)) {
            let cell = wide.bounds(&format!("calendar-day-{day}"));
            assert!(cell.right() <= px(window.0), "{day} in {window:?}: {cell:?}");
        }
    }
}
