use std::rc::Rc;

use chrono::NaiveDate;
use fern_core::{CountdownKind, Id, Store};
use gpui::{
    Entity, Focusable as _, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext,
    px, size,
};
use ui::InputMode;

use crate::CountdownView;

const PHONE: (f32, f32) = (390., 844.);
const TABLET: (f32, f32) = (820., 1180.);

fn view_with_trip(
    window: (f32, f32),
    cx: &mut TestAppContext,
) -> (Rc<Store>, Id, Entity<CountdownView>, &mut VisualTestContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(desktop_common::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
        InputMode::Touch.set(cx);
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let trip =
        store.add_countdown("Trip", NaiveDate::from_ymd_opt(2030, 5, 1).unwrap(), CountdownKind::Countdown).unwrap();
    let (view, cx) = cx.add_window_view({
        let store = store.clone();
        move |_, cx| CountdownView::new(store, cx)
    });
    cx.simulate_resize(size(px(window.0), px(window.1)));
    cx.run_until_parked();
    (store, trip.id, view, cx)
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
fn a_phone_adds_a_countdown_from_the_floating_button(cx: &mut TestAppContext) {
    let (store, _, _, cx) = view_with_trip(PHONE, cx);
    assert!(cx.debug_bounds("countdown-add").is_none(), "the header has no second add button");
    tap("countdown-floating-add", cx);
    tap("countdown-add-birthday", cx);
    cx.simulate_input("Sam");
    tap("countdown-save", cx);
    let saved = store.countdowns().unwrap();
    let birthday = saved.iter().find(|countdown| countdown.name == "Sam").unwrap();
    assert_eq!(birthday.kind, CountdownKind::Birthday);
}

#[gpui::test]
fn a_tap_on_a_card_edits_it_without_the_keyboard(cx: &mut TestAppContext) {
    let (_, trip, view, cx) = view_with_trip(PHONE, cx);
    tap(&format!("countdown-card-name-{trip}"), cx);
    assert!(cx.debug_bounds("countdown-form").is_some());
    view.update_in(cx, |view, window, cx| {
        let name = view.draft.as_ref().unwrap().name.focus_handle(cx);
        assert!(!name.is_focused(window));
    });
}

#[gpui::test]
fn a_changed_form_asks_before_it_is_lost(cx: &mut TestAppContext) {
    let (store, trip, view, cx) = view_with_trip(PHONE, cx);
    let card = format!("countdown-card-name-{trip}");
    tap(&card, cx);
    tap("countdown-close", cx);
    assert!(view.read_with(cx, |view, _| view.draft.is_none()), "nothing changed, nothing to ask");

    tap(&card, cx);
    view.update(cx, |view, cx| {
        let name = view.draft.as_ref().unwrap().name.clone();
        name.update(cx, |name, cx| name.set_text("Journey", cx));
    });
    tap("countdown-close", cx);
    assert!(view.read_with(cx, |view, _| view.draft.is_some()));
    tap("confirm-dialog-cancel", cx);
    assert!(view.read_with(cx, |view, _| view.draft.is_some()));
    tap("countdown-close", cx);
    tap("confirm-dialog-confirm", cx);
    assert!(view.read_with(cx, |view, _| view.draft.is_none()));
    assert_eq!(store.countdowns().unwrap()[0].name, "Trip");
}

#[gpui::test]
fn holding_a_card_archives_it_and_back_leaves_the_archive(cx: &mut TestAppContext) {
    let (store, trip, view, cx) = view_with_trip(PHONE, cx);
    let card = format!("countdown-card-{trip}");
    click(&card, MouseButton::Right, cx);
    tap("countdown-archive", cx);
    assert!(store.countdowns().unwrap()[0].archived);
    assert!(!view.update_in(cx, |view, window, cx| view.go_back(window, cx)));

    tap("countdown-title", cx);
    tap("countdowns-archived", cx);
    assert!(cx.debug_bounds("countdown-floating-add").is_none());
    tap("countdown-back", cx);
    assert!(!view.update_in(cx, |view, window, cx| view.go_back(window, cx)));
    assert!(cx.debug_bounds("countdown-floating-add").is_some());
}

#[gpui::test]
fn a_tablet_keeps_the_header_button_and_the_dialog(cx: &mut TestAppContext) {
    let (_, trip, _, cx) = view_with_trip(TABLET, cx);
    assert!(cx.debug_bounds("countdown-floating-add").is_none());
    assert!(cx.debug_bounds("countdown-add").is_some());
    tap(&format!("countdown-card-name-{trip}"), cx);
    assert!(cx.debug_bounds("countdown-form").is_none());
    let name = cx.debug_bounds("countdown-name").unwrap();
    assert!(name.size.height >= ui::adaptive::TOUCH_TARGET);
}
