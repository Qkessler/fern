use desktop_common::keymap;
use fern_core::{Priority, Store};
use gpui::{Modifiers, MouseButton, VisualTestContext, size};
use ui::InputMode;

use super::*;

const PHONE: gpui::Size<Pixels> = size(px(390.), px(844.));
const TABLET: gpui::Size<Pixels> = size(px(754.), px(1180.));
const DESKTOP: gpui::Size<Pixels> = size(px(1280.), px(800.));

fn matrix(
    store: &Rc<Store>,
    window_size: gpui::Size<Pixels>,
    input: InputMode,
    cx: &mut gpui::TestAppContext,
) -> (Entity<MatrixView>, VisualTestContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
        cx.set_reduce_motion(true);
    });
    let store = store.clone();
    let (view, cx) = cx.add_window_view(|window, cx| {
        let view = MatrixView::new(store, cx);
        window.focus(&view.focus_handle(cx), cx);
        view
    });
    let mut cx = cx.clone();
    cx.simulate_resize(window_size);
    cx.update(|_, cx| input.set(cx));
    cx.run_until_parked();
    (view, cx)
}

fn add(store: &Store, title: &str, priority: Priority) -> Id {
    let id = store.add_task(title).unwrap().id;
    store.set_priority(id, priority).unwrap();
    id
}

fn bounds(id: impl Into<String>, cx: &mut VisualTestContext) -> Option<gpui::Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(id.into().into_boxed_str()))
}

fn shown(id: impl Into<String>, cx: &mut VisualTestContext) -> bool {
    bounds(id, cx).is_some()
}

/// Simulated clicks count as a mouse, so the finger's mode is set again before the next frame.
fn press(id: impl Into<String>, button: MouseButton, cx: &mut VisualTestContext) {
    let id = id.into();
    let input = cx.update(|_, cx| InputMode::of(cx));
    let position = bounds(id.clone(), cx).unwrap_or_else(|| panic!("{id} isn't shown")).center();
    cx.simulate_mouse_down(position, button, Modifiers::default());
    cx.update(|_, cx| input.set(cx));
    cx.simulate_mouse_up(position, button, Modifiers::default());
    cx.update(|_, cx| input.set(cx));
    cx.run_until_parked();
}

fn click(id: impl Into<String>, cx: &mut VisualTestContext) {
    press(id, MouseButton::Left, cx);
}

fn open_menu(task: Id, cx: &mut VisualTestContext) {
    press(format!("matrix-task-{task}"), MouseButton::Right, cx);
}

fn go_back(view: &Entity<MatrixView>, cx: &mut VisualTestContext) -> bool {
    let went = cx.update(|window, cx| {
        view.update(cx, |view, cx| view.try_dismiss_transient(window, cx) || view.go_back(window, cx))
    });
    cx.run_until_parked();
    went
}

fn priority(store: &Store, id: Id) -> Priority {
    store.task(id).unwrap().unwrap().priority
}

#[gpui::test]
fn a_phone_shows_four_quadrants_then_one_then_a_task(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let urgent = add(&store, "Call the bank", Priority::High);
    let (view, mut cx) = matrix(&store, PHONE, InputMode::Touch, cx);
    let cx = &mut cx;

    let quadrants: Vec<_> = (0..4).map(|quadrant| bounds(format!("matrix-overview-{quadrant}"), cx).unwrap()).collect();
    for quadrant in &quadrants {
        assert!(quadrant.size.width > px(180.) && quadrant.size.height > px(300.), "{quadrant:?}");
        assert!(quadrant.right() <= PHONE.width && quadrant.bottom() <= PHONE.height, "{quadrant:?}");
    }
    assert_eq!(quadrants[0].top(), quadrants[1].top());
    assert_eq!(quadrants[0].left(), quadrants[2].left());

    click("matrix-open-0", cx);
    assert!(shown("matrix-pane-0", cx) && !shown("matrix-overview-0", cx));
    click(format!("matrix-task-{urgent}"), cx);
    assert!(!shown("matrix-pane-0", cx) && shown("matrix-back", cx));

    assert!(go_back(&view, cx));
    assert!(shown("matrix-pane-0", cx));
    click("matrix-back", cx);
    assert!(shown("matrix-overview-3", cx));
    assert!(!go_back(&view, cx));
}

#[gpui::test]
fn a_task_opened_from_all_four_goes_back_to_them(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = add(&store, "Call the bank", Priority::High);
    let (_, mut cx) = matrix(&store, PHONE, InputMode::Touch, cx);
    let cx = &mut cx;
    click(format!("matrix-task-{task}"), cx);
    assert!(!shown("matrix-overview-0", cx));
    click("matrix-back", cx);
    assert!(shown("matrix-overview-0", cx));
}

#[gpui::test]
fn resizing_keeps_the_open_task_the_quadrant_and_what_was_typed(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = add(&store, "Call the bank", Priority::High);
    let (view, mut cx) = matrix(&store, PHONE, InputMode::Touch, cx);
    let cx = &mut cx;
    click("matrix-open-0", cx);
    click(format!("matrix-task-{task}"), cx);
    cx.simulate_resize(DESKTOP);
    cx.run_until_parked();
    assert!(shown("matrix-quadrant-I", cx) && shown("matrix-quadrant-IV", cx));
    assert_eq!(view.read_with(cx, |view, _| view.detail_task), Some(task));
    cx.simulate_resize(PHONE);
    cx.run_until_parked();
    assert!(!shown("matrix-overview-0", cx) && !shown("matrix-pane-0", cx));
    go_back(&view, cx);
    assert!(shown("matrix-pane-0", cx));

    click("matrix-floating-add", cx);
    cx.simulate_input("Pay the rent");
    cx.simulate_resize(DESKTOP);
    cx.run_until_parked();
    assert!(shown("matrix-add-input-0", cx));
    cx.simulate_resize(PHONE);
    cx.run_until_parked();
    assert!(shown("matrix-add-sheet", cx));
    let typed = view.read_with(cx, |view, cx| view.adding.as_ref().unwrap().1.read(cx).text().to_owned());
    assert_eq!(typed, "Pay the rent");
}

#[gpui::test]
fn the_menu_moves_a_task_to_another_quadrant_without_a_drag(cx: &mut gpui::TestAppContext) {
    for (window_size, input) in [(PHONE, InputMode::Touch), (PHONE, InputMode::Mouse), (TABLET, InputMode::Touch)] {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let task = add(&store, "Call the bank", Priority::High);
        let (_, mut cx) = matrix(&store, window_size, input, cx);
        let cx = &mut cx;
        open_menu(task, cx);
        assert_eq!(shown("bottom-sheet", cx), window_size == PHONE && input.is_touch());
        for quadrant in 0..4 {
            let tile = bounds(format!("matrix-move-to-{quadrant}"), cx).unwrap();
            assert!(tile.size.height >= px(44.) && tile.right() <= window_size.width, "{tile:?}");
        }
        click("matrix-move-to-2", cx);
        assert_eq!(priority(&store, task), Priority::Low);
        assert!(!shown("matrix-move-to-2", cx));
        assert!(shown("matrix-notice", cx));
    }
}

#[gpui::test]
fn moving_to_the_same_quadrant_changes_nothing(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = add(&store, "Call the bank", Priority::High);
    let (_, mut cx) = matrix(&store, PHONE, InputMode::Touch, cx);
    let cx = &mut cx;
    open_menu(task, cx);
    click("matrix-move-to-0", cx);
    assert_eq!(priority(&store, task), Priority::High);
    assert!(!shown("matrix-move-to-0", cx) && !shown("matrix-notice", cx));
}

#[gpui::test]
fn tasks_and_quadrants_change_places_without_a_drag(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let first = add(&store, "First", Priority::High);
    let second = add(&store, "Second", Priority::High);
    let (view, mut cx) = matrix(&store, PHONE, InputMode::Touch, cx);
    let cx = &mut cx;
    let order = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.open_order(0));
    let before = order(cx);
    assert!(before == [first, second] || before == [second, first]);
    let (above, below) = view.read_with(cx, |view, _| view.neighbours(before[1], 0));
    assert_eq!((above, below), (Some(before[0]), None));
    view.update(cx, |view, cx| view.swap_tasks(before[1], before[0], 0, cx));
    assert_eq!(order(cx), [before[1], before[0]]);

    click("matrix-open-0", cx);
    click("matrix-quadrant-menu-0", cx);
    click("matrix-swap-with-3", cx);
    assert_eq!(view.read_with(cx, |view, _| view.quadrant_order), [3, 1, 2, 0]);
}

#[gpui::test]
fn the_add_sheet_saves_to_the_chosen_quadrant_and_keeps_a_draft(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (view, mut cx) = matrix(&store, PHONE, InputMode::Touch, cx);
    let cx = &mut cx;
    click("matrix-floating-add", cx);
    assert!(!shown("matrix-floating-add", cx));
    cx.simulate_input("Buy oat milk");
    assert!(go_back(&view, cx));
    assert!(!shown("matrix-add-sheet", cx));

    click("matrix-floating-add", cx);
    click("matrix-add-to-1", cx);
    click("matrix-add-submit", cx);
    let tasks = store.tasks().unwrap();
    assert_eq!((tasks.len(), tasks[0].title.as_str(), tasks[0].priority), (1, "Buy oat milk", Priority::Medium));
    assert!(shown("matrix-add-sheet", cx));
    assert!(view.read_with(cx, |view, cx| view.adding.as_ref().unwrap().1.read(cx).text().is_empty()));

    go_back(&view, cx);
    click("matrix-open-2", cx);
    click("matrix-floating-add", cx);
    cx.simulate_input("Water the plants");
    cx.simulate_keystrokes("enter");
    let added = store.tasks().unwrap().into_iter().find(|task| task.title == "Water the plants").unwrap();
    assert_eq!(added.priority, Priority::Low);
}

#[gpui::test]
fn completing_and_deleting_can_be_undone_for_a_moment(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = add(&store, "Call the bank", Priority::High);
    let (view, mut cx) = matrix(&store, PHONE, InputMode::Touch, cx);
    let cx = &mut cx;
    click(format!("matrix-check-{task}"), cx);
    assert!(store.task(task).unwrap().unwrap().is_completed());
    click("matrix-undo", cx);
    assert!(!store.task(task).unwrap().unwrap().is_completed());
    assert!(!shown("matrix-notice", cx));

    view.update(cx, |view, cx| view.delete_task(task, cx));
    cx.run_until_parked();
    assert!(shown("matrix-undo", cx));
    assert!(!go_back(&view, cx), "going back is not about the notice");
    cx.executor().advance_clock(std::time::Duration::from_secs(6));
    cx.run_until_parked();
    assert!(!shown("matrix-undo", cx));
    assert!(store.task(task).unwrap().unwrap().is_deleted());
}

#[gpui::test]
fn undo_stays_in_reach_over_an_open_task_card(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = add(&store, "Call the bank", Priority::High);
    let (view, mut cx) = matrix(&store, TABLET, InputMode::Touch, cx);
    let cx = &mut cx;
    click(format!("matrix-task-{task}"), cx);
    view.update(cx, |view, cx| view.toggle_complete(task, cx));
    cx.run_until_parked();
    assert!(store.task(task).unwrap().unwrap().is_completed());
    click("matrix-undo", cx);
    assert!(!store.task(task).unwrap().unwrap().is_completed());
    assert_eq!(view.read_with(cx, |view, _| view.detail_task), Some(task));
}

#[gpui::test]
fn the_edit_dialog_covers_the_whole_window(cx: &mut gpui::TestAppContext) {
    for (window_size, input) in [(DESKTOP, InputMode::Mouse), (TABLET, InputMode::Touch)] {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let (view, mut cx) = matrix(&store, window_size, input, cx);
        let cx = &mut cx;
        view.update(cx, |view, cx| view.start_edit(1, cx));
        cx.run_until_parked();
        assert_eq!(bounds("matrix-edit-dialog", cx).unwrap().size, window_size);
    }
}

#[gpui::test]
fn leaving_a_changed_rule_on_a_phone_asks_first(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (view, mut cx) = matrix(&store, PHONE, InputMode::Touch, cx);
    let cx = &mut cx;
    view.update(cx, |view, cx| view.start_edit(1, cx));
    cx.run_until_parked();
    assert!(shown("matrix-edit-sheet", cx));
    go_back(&view, cx);
    assert!(!shown("matrix-edit-sheet", cx), "nothing changed, nothing to ask");

    view.update(cx, |view, cx| {
        view.start_edit(1, cx);
        view.editing.as_mut().unwrap().1.priorities.push(Priority::Low);
    });
    cx.run_until_parked();
    go_back(&view, cx);
    assert!(view.read_with(cx, |view, _| view.confirm_discard && view.editing.is_some()));
    go_back(&view, cx);
    assert!(view.read_with(cx, |view, _| !view.confirm_discard && view.editing.is_some()));
    click("matrix-edit-save", cx);
    let saved = store.matrix_profiles().unwrap()[0].rules[1].priorities.clone();
    assert_eq!(saved, [Priority::Medium, Priority::Low]);
}

#[gpui::test]
fn a_mouse_on_a_desktop_gets_none_of_it(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = add(&store, "Call the bank", Priority::High);
    let (_, mut cx) = matrix(&store, DESKTOP, InputMode::Mouse, cx);
    let cx = &mut cx;
    assert!(!shown("matrix-floating-add", cx) && !shown("matrix-overview-0", cx));
    assert!((bounds(format!("matrix-task-{task}"), cx).unwrap().size.height) < px(44.));
    open_menu(task, cx);
    assert!(!shown("matrix-move-to-0", cx));
    cx.simulate_keystrokes("escape");
    click(format!("matrix-check-{task}"), cx);
    assert!(store.task(task).unwrap().unwrap().is_completed());
    assert!(!shown("matrix-notice", cx));
}
