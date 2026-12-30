use std::rc::Rc;

use fern_core::{Horizon, Id, Store};
use gpui::{
    Entity, Focusable as _, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext,
    px, size,
};
use ui::InputMode;

use crate::HorizonsView;
use crate::column::HorizonSlot;

fn view_with_goal(
    width: f32,
    cx: &mut TestAppContext,
) -> (Rc<Store>, Id, Entity<HorizonsView>, &mut VisualTestContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(desktop_common::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
        InputMode::Touch.set(cx);
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let goal = store.add_task("Learn to sail").unwrap();
    store.set_horizon(goal.id, Some(Horizon::current_week(HorizonsView::today()))).unwrap();
    let (view, cx) = cx.add_window_view({
        let store = store.clone();
        move |window, cx| HorizonsView::new(store, window, cx)
    });
    cx.simulate_resize(size(px(width), px(844.)));
    cx.run_until_parked();
    (store, goal.id, view, cx)
}

fn click(id: &str, button: MouseButton, cx: &mut VisualTestContext) {
    let id: &'static str = Box::leak(id.to_owned().into_boxed_str());
    let position = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} isn't on screen")).center();
    let modifiers = Modifiers::default();
    cx.simulate_event(MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false });
    cx.simulate_event(MouseUpEvent { button, position, modifiers, click_count: 1 });
    cx.run_until_parked();
}

fn tap(id: &str, cx: &mut VisualTestContext) {
    click(id, MouseButton::Left, cx);
}

#[gpui::test]
fn a_phone_shows_one_period_and_adds_to_it(cx: &mut TestAppContext) {
    let (store, goal, _, cx) = view_with_goal(390., cx);
    let row: &'static str = Box::leak(format!("horizons-task-{goal}").into_boxed_str());
    assert!(cx.debug_bounds(row).is_none(), "it opens on today");
    tap("horizons-chip-week", cx);
    assert!(cx.debug_bounds(row).unwrap().size.height >= ui::adaptive::TOUCH_TARGET);

    tap("horizons-period-next", cx);
    assert!(cx.debug_bounds(row).is_none());
    tap("horizons-floating-add", cx);
    cx.simulate_input("Sail to the island");
    tap("horizons-add-submit", cx);
    let next_week = Horizon::current_week(HorizonsView::today()).shift(1);
    let added = store.tasks().unwrap().into_iter().find(|task| task.title == "Sail to the island").unwrap();
    assert_eq!(added.horizon, Some(next_week));
    tap("horizons-period-current", cx);
    assert!(cx.debug_bounds("horizons-add-submit").is_none(), "a tap outside the sheet only closes it");
    tap("horizons-period-current", cx);
    assert!(cx.debug_bounds(row).is_some());
}

#[gpui::test]
fn holding_a_task_moves_it_without_dragging(cx: &mut TestAppContext) {
    let (store, goal, view, cx) = view_with_goal(390., cx);
    tap("horizons-chip-week", cx);
    click(&format!("horizons-task-{goal}"), MouseButton::Right, cx);
    tap("horizons-move-life", cx);
    assert_eq!(store.task(goal).unwrap().unwrap().horizon, Some(Horizon::Life));
    view.update_in(cx, |view, window, cx| {
        assert!(!view.dismiss_transient(window, cx), "the menu closed");
        assert!(!view.go_back(window, cx), "holding doesn't open the details");
    });
}

#[gpui::test]
fn a_phone_shows_the_details_alone_and_goes_back(cx: &mut TestAppContext) {
    let (_, goal, view, cx) = view_with_goal(390., cx);
    tap("horizons-chip-week", cx);
    tap(&format!("horizons-task-{goal}"), cx);
    assert!(cx.debug_bounds("horizons-details").is_some());
    assert!(cx.debug_bounds("horizons-period").is_none());
    tap("horizons-back", cx);
    assert!(cx.debug_bounds("horizons-period").is_some());
    assert_eq!(view.read_with(cx, |view, _| view.shown.slot), HorizonSlot::Week);
    view.update_in(cx, |view, window, cx| view.go_home(window, cx));
    assert_eq!(view.read_with(cx, |view, _| view.shown.slot), HorizonSlot::Today);
}

#[gpui::test]
fn a_tablet_keeps_the_columns_with_room_for_a_finger(cx: &mut TestAppContext) {
    let (_, goal, view, cx) = view_with_goal(772., cx);
    assert!(cx.debug_bounds("horizons-period").is_none());
    let row: &'static str = Box::leak(format!("horizons-task-{goal}").into_boxed_str());
    let row = cx.debug_bounds(row).unwrap();
    assert!(row.size.width >= px(200.) && row.size.height >= ui::adaptive::TOUCH_TARGET);
    let pager = cx.debug_bounds("horizons-week-next").unwrap();
    assert!(pager.size.height >= ui::adaptive::TOUCH_TARGET);
    view.update(cx, |view, cx| view.focus_horizon(Horizon::current_month(HorizonsView::today()).shift(2), cx));
    cx.simulate_resize(size(px(390.), px(844.)));
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| (view.shown.slot, view.shown.offset)), (HorizonSlot::Month, 2));
}

#[gpui::test]
fn a_tap_at_the_edge_of_the_add_field_keeps_typing_in_it(cx: &mut TestAppContext) {
    let (_, _, view, cx) = view_with_goal(390., cx);
    tap("horizons-floating-add", cx);
    view.update_in(cx, |view, window, cx| window.focus(&view.focus_handle(cx), cx));
    let field = cx.debug_bounds("horizons-add-field").unwrap();
    let edge = gpui::point(field.center().x, field.top() + px(4.));
    cx.simulate_click(edge, Modifiers::default());
    cx.simulate_input("Pack");
    view.read_with(cx, |view, cx| assert_eq!(view.inline_add.as_ref().unwrap().1.read(cx).text(), "Pack"));
}

#[gpui::test]
fn closing_the_add_sheet_keeps_what_was_typed(cx: &mut TestAppContext) {
    let (store, _, view, cx) = view_with_goal(390., cx);
    tap("horizons-floating-add", cx);
    cx.simulate_input("Buy rope");
    view.update_in(cx, |view, window, cx| assert!(view.dismiss_transient(window, cx)));
    cx.run_until_parked();
    tap("horizons-floating-add", cx);
    tap("horizons-add-submit", cx);
    assert!(store.tasks().unwrap().iter().any(|task| task.title == "Buy rope"));
    view.read_with(cx, |view, _| assert!(view.unsent_add.is_empty()));
}
