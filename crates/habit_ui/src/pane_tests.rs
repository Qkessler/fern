use super::*;
use fern_core::habit::{Goal, HabitDraft};
use gpui::{
    Bounds, Modifiers, PlatformInput, TestAppContext, TouchEvent, TouchId, TouchPhase, VisualTestContext,
};
use ui::adaptive::{InputMode, TOUCH_TARGET};

const PHONE: (f32, f32) = (390., 844.);
const TABLET: (f32, f32) = (820., 1180.);
const DESKTOP: (f32, f32) = (1280., 800.);
const NAMES: [&str; 3] = ["Read", "Meditate", "Walk"];

struct Screen<'a> {
    view: Entity<HabitView>,
    store: Rc<Store>,
    habits: Vec<Id>,
    today: NaiveDate,
    cx: &'a mut VisualTestContext,
}

fn screen(size: (f32, f32), input: InputMode, cx: &mut TestAppContext) -> Screen<'_> {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let habits = NAMES.map(|name| store.add_habit(name).unwrap().id).to_vec();
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.set_reduce_motion(true);
        desktop_common::keymap::load_default(&assets::Assets, cx).unwrap();
        input.set(cx);
    });
    let (view, cx) = cx.add_window_view(|_, cx| HabitView::new(store.clone(), cx));
    let mut screen = Screen { view, store, habits, today: Local::now().date_naive(), cx };
    screen.resize(size);
    screen
}

impl Screen<'_> {
    fn resize(&mut self, (width, height): (f32, f32)) {
        self.cx.simulate_resize(gpui::size(px(width), px(height)));
        self.cx.run_until_parked();
    }

    fn update<R>(&mut self, change: impl FnOnce(&mut HabitView, &mut Window, &mut Context<HabitView>) -> R) -> R {
        let view = self.view.clone();
        let result = self.cx.update(|window, cx| view.update(cx, |view, cx| change(view, window, cx)));
        self.cx.run_until_parked();
        result
    }

    fn bounds(&mut self, selector: &str) -> Option<Bounds<Pixels>> {
        self.cx.debug_bounds(selector.to_owned().leak())
    }

    fn shown(&mut self, selector: &str) -> bool {
        self.bounds(selector).is_some()
    }

    fn row(&self, index: usize) -> String {
        format!("habit-row-{}", self.habits[index])
    }

    fn checkin(&self, index: usize, days_ago: i64) -> String {
        format!("checkin-{}-{}", self.habits[index], self.today - Duration::days(days_ago))
    }

    /// Whether the habits and whether a habit's details are on screen.
    fn panes(&mut self) -> [bool; 2] {
        let row = self.row(0);
        [self.shown(&row), self.shown("habit-detail-more")]
    }

    fn done(&self, index: usize) -> bool {
        self.store.checkins(self.habits[index]).unwrap().contains(&self.today)
    }

    fn names(&self) -> Vec<String> {
        self.store.habits().unwrap().into_iter().map(|habit| habit.name).collect()
    }

    fn center(&mut self, selector: &str) -> Point<Pixels> {
        self.bounds(selector).unwrap_or_else(|| panic!("{selector} is not shown")).center()
    }

    fn touch(&mut self, position: Point<Pixels>, phase: TouchPhase) {
        self.cx.update(|window, cx| {
            let touch = TouchEvent { id: TouchId(1), phase, position, predicted_position: None, force: None };
            window.dispatch_event(PlatformInput::Touch(touch), cx);
        });
        self.cx.run_until_parked();
    }

    fn tap(&mut self, selector: &str) {
        let position = self.center(selector);
        self.touch(position, TouchPhase::Started);
        self.touch(position, TouchPhase::Ended);
    }

    fn click(&mut self, selector: &str) {
        let position = self.center(selector);
        self.cx.simulate_click(position, Modifiers::default());
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn compact_shows_the_habits_or_one_habit(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    assert_eq!(screen.panes(), [true, false]);

    let row = screen.row(0);
    screen.tap(&row);
    assert_eq!(screen.panes(), [false, true]);
    screen.tap("habit-back");
    assert_eq!(screen.panes(), [true, false]);
    assert!(!screen.update(|view, window, cx| view.go_back(window, cx)));

    screen.tap(&row);
    screen.resize(TABLET);
    assert_eq!(screen.panes(), [true, true]);
    screen.resize(PHONE);
    assert_eq!(screen.panes(), [false, true]);
}

#[gpui::test]
fn going_back_leads_from_the_archived_habits_to_the_active_ones(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    screen.tap("habit-title");
    assert!(screen.shown("bottom-sheet"));
    screen.tap("habits-archived");
    assert!(!screen.shown("bottom-sheet"));
    assert_eq!(screen.panes(), [false, false]);
    assert!(screen.update(|view, window, cx| view.go_back(window, cx)));
    assert_eq!(screen.panes(), [true, false]);
}

#[gpui::test]
fn deleting_the_open_habit_uncovers_the_others(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    let row = screen.row(2);
    screen.tap(&row);
    screen.tap("habit-detail-more");
    screen.tap("habit-delete-entry");
    assert!(screen.update(|view, _, _| view.confirm.is_some()));
    screen.update(|view, _, cx| view.execute_confirm(cx));
    assert_eq!(screen.panes(), [true, false]);
    assert_eq!(screen.names(), NAMES[..2]);
}

#[gpui::test]
fn a_tap_beside_the_name_checks_in_without_opening_the_habit(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    let (today, yesterday) = (screen.checkin(0, 0), screen.checkin(0, 1));
    assert!(!screen.shown(&yesterday), "a phone's row has one day");
    screen.tap(&today);
    assert!(screen.done(0));
    assert_eq!(screen.panes(), [true, false]);

    let day = format!("habit-day-{}", screen.today - Duration::days(1));
    screen.tap(&day);
    assert!(!screen.shown(&today));
    screen.tap(&yesterday);
    let checkins = screen.store.checkins(screen.habits[0]).unwrap();
    assert_eq!(checkins.len(), 2);
}

#[gpui::test]
fn the_details_check_in_from_their_bottom_edge(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    let row = screen.row(1);
    screen.tap(&row);
    screen.tap("habit-checkin-today");
    assert!(screen.done(1));

    let water = screen
        .store
        .create_habit(&HabitDraft {
            name: "Drink water".into(),
            goal: Some(Goal::new(8., "glasses")),
            ..Default::default()
        })
        .unwrap();
    screen.update(|view, _, cx| {
        view.reload(cx);
        view.select(water.id, cx);
    });
    screen.tap("habit-checkin-today");
    assert!(screen.shown("habit-amount-modal") && screen.shown("bottom-sheet"));
}

#[gpui::test]
fn a_finger_finds_a_target_in_everything_it_hits_often(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    let day = format!("habit-day-{}", screen.today);
    let check = |screen: &mut Screen, ids: &[&str]| {
        for id in ids {
            let size = screen.bounds(id).unwrap_or_else(|| panic!("{id} is not shown")).size;
            assert!(size.width >= TOUCH_TARGET && size.height >= TOUCH_TARGET, "{id} is {size:?}");
        }
    };
    let (row, today) = (screen.row(0), screen.checkin(0, 0));
    check(&mut screen, &[&day, &row, &today, "habit-title", "habit-floating-add"]);
    screen.tap(&row);
    let date = format!("detail-day-{}", screen.today);
    check(&mut screen, &["habit-back", "habit-checkin-today", &date]);
}

#[gpui::test]
fn a_changed_form_asks_before_a_finger_closes_it(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    screen.tap("habit-floating-add");
    assert!(screen.shown("habit-edit"));
    screen.tap("habit-edit-close");
    assert!(!screen.shown("habit-edit"), "nothing was typed");

    screen.tap("habit-floating-add");
    screen.cx.simulate_input("Stretch");
    screen.tap("habit-edit-close");
    assert!(screen.shown("habit-edit"));
    assert!(screen.update(|view, _, _| matches!(view.confirm, Some(ConfirmAction::DiscardChanges))));
    screen.update(|view, _, cx| view.dismiss_transient(cx));
    assert!(screen.shown("habit-edit") && screen.update(|view, _, _| view.confirm.is_none()));

    screen.tap("habit-edit-save");
    assert!(!screen.shown("habit-edit"));
    assert_eq!(screen.names().last().unwrap(), "Stretch");
}

#[gpui::test]
fn a_menu_moves_habits_for_a_finger_that_cannot_drag_them(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    let row = screen.row(2);
    let (position, habit) = (screen.center(&row), screen.habits[2]);
    screen.update(|view, _, cx| view.open_card_menu(habit, position, cx));
    assert!(screen.shown("bottom-sheet"));
    screen.tap("habit-move-up");
    assert_eq!(screen.names(), ["Read", "Walk", "Meditate"]);
}

#[gpui::test]
fn expanded_with_a_mouse_has_nothing_of_the_phone(cx: &mut TestAppContext) {
    let mut screen = screen(DESKTOP, InputMode::Mouse, cx);
    let row = screen.row(0);
    screen.click(&row);
    assert_eq!(screen.panes(), [true, true]);
    for days_ago in 0..7 {
        let day = screen.checkin(0, days_ago);
        assert!(screen.shown(&day));
    }
    for id in ["habit-back", "habit-floating-add", "habit-detail-hero"] {
        assert!(!screen.shown(id), "{id}");
    }
    assert!(!screen.update(|view, window, cx| view.go_back(window, cx)));

    screen.click("habit-add");
    assert!(screen.update(|view, _, _| view.editing.is_some()));
    assert!(!screen.shown("bottom-sheet"));
}

#[gpui::test]
fn moving_a_habit_passes_the_one_a_day_shows_beside_it(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    let (first, hidden, last) = (screen.habits[0], screen.habits[1], screen.habits[2]);
    let tomorrow = screen.today + Duration::days(1);
    screen.store.set_habit_span(hidden, Some(tomorrow), None).unwrap();
    let today = screen.today;
    screen.update(|view, _, cx| {
        view.reload(cx);
        view.selected_date = Some(today);
        assert_eq!(view.shown_beside(last, cx), [first, last]);
        view.move_habit(last, -1, cx);
        assert_eq!(view.shown_beside(last, cx), [last, first]);
        view.move_habit(last, 1, cx);
        assert_eq!(view.shown_beside(last, cx), [first, last]);
    });
}

#[gpui::test]
fn escape_in_a_changed_note_asks_a_finger_first(cx: &mut TestAppContext) {
    let mut screen = screen(TABLET, InputMode::Touch, cx);
    let (habit, today) = (screen.habits[0], screen.today);
    screen.update(|view, window, cx| view.open_log_modal(habit, today, false, window, cx));
    screen.tap("habit-log-note");
    screen.cx.simulate_input("Two chapters");
    screen.cx.simulate_keystrokes("escape");
    assert!(screen.update(|view, _, _| matches!(view.confirm, Some(ConfirmAction::DiscardChanges))));
    assert!(screen.shown("habit-log-note"));
}

#[gpui::test]
fn a_tablet_has_room_for_a_finger_in_its_pickers(cx: &mut TestAppContext) {
    let mut screen = screen(TABLET, InputMode::Touch, cx);
    let week: Vec<String> = (0..7).map(|days_ago| screen.checkin(0, days_ago)).collect();
    screen.tap("habit-add");
    screen.tap("habit-edit-freq");
    let field = screen.bounds("habit-edit-freq").unwrap();
    assert!(screen.bounds("freq-tab-0").unwrap().top() > field.bottom());
    let weekdays: Vec<String> = (0..7).map(|day| format!("freq-wd-{day}")).collect();
    for size in [TABLET, (768., 1024.), (700., 1000.)] {
        screen.resize(size);
        for id in week.iter().chain(&weekdays) {
            let Some(bounds) = screen.bounds(id) else { continue };
            let size = bounds.size;
            assert!(size.width >= TOUCH_TARGET && size.height >= TOUCH_TARGET, "{id} is {size:?}");
        }
    }
    assert!(screen.shown("freq-wd-6"));
}

#[gpui::test]
fn a_tap_at_the_edge_of_a_field_focuses_it(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    let habit = screen.habits[0];
    screen.update(|view, window, cx| view.open_edit_modal(habit, window, cx));
    let field = screen.bounds("habit-edit-name").unwrap();
    let edge = gpui::point(field.center().x, field.top() + px(4.));
    screen.touch(edge, TouchPhase::Started);
    screen.touch(edge, TouchPhase::Ended);
    screen.cx.simulate_input("!");
    let name = screen.update(|view, _, cx| view.editing.as_ref().unwrap().name.read(cx).text().to_owned());
    assert!(name.contains('!'), "{name}");
}
