use super::*;
use gpui::{
    Modifiers, MouseButton, PlatformInput, Point, TestAppContext, TouchEvent, TouchId, TouchPhase,
    VisualTestContext,
};
use ui::adaptive::{InputMode, TOUCH_TARGET};

const PHONE: (f32, f32) = (390., 844.);
const TABLET: (f32, f32) = (820., 1180.);
const DESKTOP: (f32, f32) = (1280., 800.);

struct Screen<'a> {
    view: Entity<TodoView>,
    store: Rc<Store>,
    task: Id,
    other: Id,
    cx: &'a mut VisualTestContext,
}

fn screen(size: (f32, f32), input: InputMode, cx: &mut TestAppContext) -> Screen<'_> {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let due = Some((TodoView::today(), None));
    let tasks = ["Water the plants", "Call the bank"].map(|title| store.add_task(title).unwrap());
    for task in &tasks {
        store.update_task(task.id, &fern_core::TaskPatch { due: Some(due), ..Default::default() }).unwrap();
    }
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        cx.set_reduce_motion(true);
        crate::keymap::load_default(&assets::Assets, cx).unwrap();
        input.set(cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| TodoView::new(store.clone(), window, cx));
    let mut screen = Screen { view, store, task: tasks[0].id, other: tasks[1].id, cx };
    screen.resize(size);
    screen.update(|view, window, cx| view.select_view(View::Today, window, cx));
    screen
}

impl Screen<'_> {
    fn resize(&mut self, (width, height): (f32, f32)) {
        self.cx.simulate_resize(gpui::size(px(width), px(height)));
        self.cx.run_until_parked();
    }

    fn update<R>(&mut self, change: impl FnOnce(&mut TodoView, &mut Window, &mut Context<TodoView>) -> R) -> R {
        let view = self.view.clone();
        let result = self.cx.update(|window, cx| view.update(cx, |view, cx| change(view, window, cx)));
        self.cx.run_until_parked();
        result
    }

    fn bounds(&mut self, selector: &str) -> Option<gpui::Bounds<Pixels>> {
        self.cx.debug_bounds(selector.to_owned().leak())
    }

    fn shown(&mut self, selector: &str) -> bool {
        self.bounds(selector).is_some()
    }

    fn row(&self) -> String {
        format!("task-row-{}", self.task)
    }

    /// Which of the lists, the tasks and the details are on screen.
    fn panes(&mut self) -> [bool; 3] {
        let row = self.row();
        [self.shown("lists-heading"), self.shown(&row), self.shown("task-detail-header")]
    }

    fn touch(&mut self, position: Point<Pixels>, phase: TouchPhase) {
        self.cx.update(|window, cx| {
            let touch = TouchEvent { id: TouchId(1), phase, position, predicted_position: None, force: None };
            window.dispatch_event(PlatformInput::Touch(touch), cx);
        });
        self.cx.run_until_parked();
    }

    fn tap(&mut self, selector: &str) {
        let position = self.bounds(selector).unwrap_or_else(|| panic!("{selector} is not shown")).center();
        self.touch(position, TouchPhase::Started);
        self.touch(position, TouchPhase::Ended);
    }

    #[cfg(not(windows))]
    fn hold(&mut self, selector: &str) {
        let position = self.bounds(selector).unwrap_or_else(|| panic!("{selector} is not shown")).center();
        self.touch(position, TouchPhase::Started);
        self.cx.executor().advance_clock(std::time::Duration::from_millis(600));
        self.cx.run_until_parked();
        self.touch(position, TouchPhase::Ended);
    }
}

#[gpui::test]
fn compact_shows_one_pane_and_goes_back_through_them(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    assert_eq!(screen.panes(), [false, true, false]);

    let row = screen.row();
    screen.tap(&row);
    assert_eq!(screen.panes(), [false, false, true]);
    let task = screen.task;
    assert_eq!(screen.update(|view, _, cx| view.detail.read(cx).task_id()), Some(task));

    screen.cx.simulate_keystrokes("escape");
    assert_eq!(screen.panes(), [false, true, false]);

    assert!(screen.update(|view, window, cx| view.go_back(window, cx)));
    assert_eq!(screen.panes(), [true, false, false]);
    assert!(!screen.update(|view, window, cx| view.can_go_back() || view.go_back(window, cx)));

    screen.tap("lists-item-view-Inbox");
    assert_eq!(screen.panes(), [false, true, false]);
}

#[gpui::test]
fn medium_shows_two_panes_and_goes_back_to_the_lists(cx: &mut TestAppContext) {
    let mut screen = screen(TABLET, InputMode::Touch, cx);
    assert_eq!(screen.panes(), [true, true, false]);

    let row = screen.row();
    screen.tap(&row);
    assert_eq!(screen.panes(), [false, true, true]);

    assert!(screen.update(|view, window, cx| view.go_back(window, cx)));
    assert_eq!(screen.panes(), [true, true, false]);
}

#[gpui::test]
fn expanded_shows_every_pane_and_nothing_of_the_phone(cx: &mut TestAppContext) {
    let mut screen = screen(DESKTOP, InputMode::Mouse, cx);
    let row = screen.row();
    let position = screen.bounds(&row).unwrap().center();
    screen.cx.simulate_click(position, Modifiers::default());
    assert_eq!(screen.panes(), [true, true, true]);
    assert!(!screen.update(|view, _, _| view.can_go_back()));
    assert!(!screen.shown("floating-add"));
    assert!(!screen.shown("pane-bar"));
    assert!(screen.shown("quick-add-box"));

    let other = format!("task-row-{}", screen.other);
    let position = screen.bounds(&other).unwrap().center();
    screen.cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::default());
    screen.cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::default());
    screen.cx.run_until_parked();
    assert!(screen.shown("submenu-task-menu-tags"));
    assert!(!screen.shown("bottom-sheet"));
}

#[gpui::test]
fn resizing_keeps_the_open_task_and_what_is_being_typed(cx: &mut TestAppContext) {
    let mut screen = screen(DESKTOP, InputMode::Mouse, cx);
    let task = screen.task;
    screen.update(|view, window, cx| {
        view.open_task(task, cx);
        view.focus_new_task(window, cx);
    });
    screen.cx.simulate_input("Buy oat milk");

    for size in [TABLET, PHONE, TABLET, DESKTOP] {
        screen.resize(size);
        let (selected, detail, typed) = screen.update(|view, _, cx| {
            (view.selected, view.detail.read(cx).task_id(), view.quick_add.input.read(cx).text().to_owned())
        });
        assert_eq!((selected, detail), (Some(task), Some(task)), "at {size:?}");
        assert_eq!(typed, "Buy oat milk", "at {size:?}");
        assert_eq!(screen.shown("add-sheet"), size == PHONE, "at {size:?}");
    }

    screen.resize(PHONE);
    screen.cx.simulate_input(" today");
    screen.cx.simulate_keystrokes("enter");
    let titles: Vec<_> = screen.store.tasks().unwrap().into_iter().map(|task| task.title).collect();
    assert!(titles.contains(&"Buy oat milk".to_owned()), "{titles:?}");
}

#[gpui::test]
fn the_floating_button_adds_a_task_and_a_dismissed_draft_comes_back(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    screen.tap("floating-add");
    assert!(screen.shown("add-sheet"));
    assert!(!screen.shown("floating-add"));
    screen.cx.simulate_input("Buy oat milk");

    screen.cx.simulate_keystrokes("escape");
    assert!(!screen.shown("add-sheet"));
    screen.tap("floating-add");
    assert_eq!(screen.update(|view, _, cx| view.quick_add.input.read(cx).text().to_owned()), "Buy oat milk");

    screen.cx.simulate_keystrokes("enter");
    assert_eq!(screen.store.tasks().unwrap().len(), 3);
}

/// On Windows the gestures in `desktop_common::touch` make the right click, not GPUI's touch events.
#[cfg(not(windows))]
#[gpui::test]
fn a_long_press_opens_the_task_menu_as_a_sheet(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    let row = screen.row();
    screen.hold(&row);
    assert!(screen.shown("bottom-sheet"));
    assert!(screen.shown("submenu-task-menu-tags"));
    assert_eq!(screen.panes(), [false, true, false], "the press must not also open the task");

    screen.cx.simulate_keystrokes("escape");
    assert!(!screen.shown("bottom-sheet"));
}

fn height_of_a_quick_date(size: (f32, f32), input: InputMode, cx: &mut TestAppContext) -> Pixels {
    let mut screen = screen(size, input, cx);
    if input == InputMode::Touch {
        screen.tap("floating-add");
    }
    screen.update(|view, _, cx| {
        view.quick_add.date_month = Some(crate::calendar::month_start(TodoView::today()));
        cx.notify();
    });
    screen.bounds("add-date-tomorrow").unwrap().size.height
}

#[gpui::test]
fn the_icons_of_the_date_sheet_have_words_for_a_finger(cx: &mut TestAppContext) {
    let height = height_of_a_quick_date(PHONE, InputMode::Touch, cx);
    assert!(height > TOUCH_TARGET, "{height:?} has room for an icon and its word");
}

#[gpui::test]
fn the_icons_of_the_date_popover_stay_small_for_a_mouse(cx: &mut TestAppContext) {
    assert_eq!(height_of_a_quick_date(DESKTOP, InputMode::Mouse, cx), px(30.));
}

#[gpui::test]
fn a_habits_menu_is_a_sheet_on_a_phone_and_stays_inside_a_desktop_window(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    let habit = screen.store.add_habit("Meditate").unwrap().id;
    let near_the_corner = gpui::point(px(380.), px(790.));
    screen.update(|view, _, cx| {
        view.reload(cx);
        view.overlays.habit_menu = Some((habit, near_the_corner));
        cx.notify();
    });
    assert!(screen.shown("bottom-sheet"));

    screen.update(|_, _, cx| InputMode::Mouse.set(cx));
    screen.resize(DESKTOP);
    assert!(!screen.shown("bottom-sheet"));
    let menu = screen.bounds("habit-menu").unwrap();
    assert!(menu.bottom() <= px(DESKTOP.1), "{menu:?}");
}

#[gpui::test]
fn date_priority_and_list_open_as_sheets_only_in_a_compact_touch_window(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    let row = screen.row();
    screen.tap(&row);
    for control in ["task-detail-due-date", "task-detail-priority", "task-detail-list"] {
        screen.tap(control);
        assert!(screen.shown("bottom-sheet"), "{control}");
        screen.cx.simulate_keystrokes("escape");
        assert!(!screen.shown("bottom-sheet"), "{control}");
        assert!(screen.shown("task-detail-header"), "closing the sheet of {control} keeps the task open");
    }

    screen.resize(TABLET);
    screen.tap("task-detail-priority");
    assert!(!screen.shown("bottom-sheet"));
}

#[gpui::test]
fn a_deleted_task_leaves_the_details(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    let row = screen.row();
    screen.tap(&row);
    let task = screen.task;
    screen.update(|view, _, cx| view.delete(task, cx));
    let other = format!("task-row-{}", screen.other);
    assert!(!screen.shown("task-detail-header"), "another task must not take its place");
    assert!(screen.shown(&other));
}

#[gpui::test]
fn a_finger_gets_targets_of_44_pixels_and_a_mouse_keeps_the_rows(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    let row = screen.row();
    assert!(screen.bounds(&row).unwrap().size.height >= TOUCH_TARGET);
    assert!(screen.bounds("floating-add").unwrap().size.width >= TOUCH_TARGET);

    screen.resize(DESKTOP);
    screen.update(|_, _, cx| InputMode::Mouse.set(cx));
    screen.cx.run_until_parked();
    assert_eq!(screen.bounds(&row).unwrap().size.height, px(ROW_HEIGHT));
}

#[gpui::test]
fn the_keyboard_covers_neither_the_add_sheet_nor_the_details_bar(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    screen.tap("floating-add");
    let window = screen.cx.update(|window, _| window.window_handle());
    let above_keyboard = gpui::Bounds::new(gpui::point(px(0.), px(0.)), gpui::size(px(390.), px(508.)));
    screen.cx.simulate_window_visual_viewport_change(window, above_keyboard);
    screen.cx.run_until_parked();
    assert!(screen.bounds("add-sheet").unwrap().bottom() <= px(508.));

    screen.cx.simulate_keystrokes("escape");
    let row = screen.row();
    screen.tap(&row);
    assert!(screen.bounds("task-detail-list").unwrap().bottom() <= px(508.));
}

#[gpui::test]
fn rescheduling_a_task_keeps_it_open_on_a_phone(cx: &mut TestAppContext) {
    let mut screen = screen(PHONE, InputMode::Touch, cx);
    let row = screen.row();
    screen.tap(&row);
    let task = screen.task;
    let tomorrow = Some((TodoView::today() + chrono::Days::new(1), None));
    let patch = fern_core::TaskPatch { due: Some(tomorrow), ..Default::default() };
    screen.store.update_task(task, &patch).unwrap();
    screen.update(|view, _, cx| view.reload(cx));
    assert!(screen.shown("task-detail-header"));
    assert_eq!(screen.update(|view, _, cx| view.detail.read(cx).task_id()), Some(task));

    screen.cx.simulate_keystrokes("escape");
    assert!(!screen.shown(&row), "it left Today");
}

#[gpui::test]
fn the_lists_button_works_beside_open_details_in_a_medium_window(cx: &mut TestAppContext) {
    let mut screen = screen(TABLET, InputMode::Mouse, cx);
    let task = screen.task;
    screen.update(|view, _, cx| view.open_task(task, cx));
    assert_eq!(screen.panes(), [false, true, true]);
    screen.update(|view, _, cx| view.toggle_lists(cx));
    assert_eq!(screen.panes(), [true, true, false]);
    screen.update(|view, _, cx| view.toggle_lists(cx));
    assert_eq!(screen.panes(), [false, true, false]);
}

#[gpui::test]
fn the_compact_header_fits_in_every_language(cx: &mut TestAppContext) {
    let mut screen = screen((402., 660.), InputMode::Touch, cx);
    let list = screen.store.create_list("Projekt mit einem besonders langen Namen für den Test").unwrap().id;
    screen.update(|view, window, cx| {
        view.reload(cx);
        view.select_view(View::List(list), window, cx);
    });
    for locale in [i18n::Locale::En, i18n::Locale::Ru, i18n::Locale::De] {
        screen.update(|_, _, cx| cx.set_global(i18n::CurrentLocale(locale)));
        for width in [320., 402.] {
            screen.resize((width, 660.));
            let title = screen.bounds("todo-header-title").unwrap();
            let sort = screen.bounds("task-sort-menu-trigger").unwrap();
            let more = screen.bounds("todo-header-more").unwrap();
            assert!(title.size.width >= px(65.) && title.right() <= sort.left(), "{locale:?} at {width}: {title:?}, {sort:?}");
            assert!(sort.right() <= more.left() && more.right() <= px(width), "{locale:?} at {width}: {more:?}");
        }
    }
}
