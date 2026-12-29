use std::rc::Rc;

use fern_core::Store;
use gpui::{AppContext as _, Context, Entity, IntoElement, Render, TestAppContext, VisualTestContext, Window, px, size};
use ui::prelude::*;

use super::{Page, SettingsHost, SettingsWindow};

struct Connection;

impl Render for Connection {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().h(px(40.)).test_id(|| "connection".to_owned())
    }
}

fn browser_host(cx: &mut gpui::App) -> SettingsHost {
    let connection = cx.new(|_| Connection).into();
    SettingsHost::in_browser(connection, cx)
}

#[gpui::test]
fn a_browser_is_offered_only_the_pages_that_work_there(cx: &mut TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (settings, cx): (Entity<SettingsWindow>, &mut VisualTestContext) = cx.add_window_view(|_, cx| {
        let host = browser_host(cx);
        SettingsWindow::new(store, host, cx)
    });
    cx.simulate_resize(size(px(900.), px(720.)));
    for offered in ["features", "smart-list", "notifications", "date-time", "appearance", "more", "sync", "about"] {
        assert!(cx.debug_bounds(format!("settings-{offered}").leak()).is_some(), "{offered}");
    }
    for withheld in ["sticky", "integrations", "plugins", "shortcuts"] {
        assert!(cx.debug_bounds(format!("settings-{withheld}").leak()).is_none(), "{withheld}");
    }

    let sync = cx.debug_bounds("settings-sync").unwrap();
    cx.simulate_click(sync.center(), gpui::Modifiers::default());
    assert!(cx.debug_bounds("connection").is_some());
    assert!(cx.debug_bounds("sync-server-input").is_none());

    settings.update(cx, |settings, cx| settings.set_page(Page::Plugins, cx));
    assert_eq!(settings.read_with(cx, |settings, _| settings.current_page()), Page::default());
}

fn open_embedded(width: f32, height: f32, cx: &mut TestAppContext) -> (Entity<SettingsWindow>, &mut VisualTestContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(desktop_common::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (settings, cx) = cx.add_window_view(|window, cx| {
        let host = browser_host(cx);
        SettingsWindow::embedded(store, host, None, window, cx)
    });
    cx.simulate_resize(size(px(width), px(height)));
    (settings, cx)
}

fn click(id: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} isn't shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
}

#[gpui::test]
fn a_phone_shows_the_list_of_pages_then_one_page_and_goes_back(cx: &mut TestAppContext) {
    let (settings, cx) = open_embedded(390., 844., cx);
    let dismissals = Rc::new(std::cell::Cell::new(0));
    let counted = dismissals.clone();
    cx.update(|_, cx| {
        cx.subscribe(&settings, move |_, event, _| {
            if matches!(event, super::SettingsEvent::Dismissed) {
                counted.set(counted.get() + 1);
            }
        })
        .detach();
    });
    assert!(cx.debug_bounds("settings-page").is_none());
    assert_eq!(cx.debug_bounds("settings-appearance").unwrap().right(), px(390. - 12.));

    click("settings-more", cx);
    assert_eq!(cx.debug_bounds("settings-page").unwrap().size.width, px(390.));
    assert!(cx.debug_bounds("settings-appearance").is_none());

    click("settings-back", cx);
    assert!(cx.debug_bounds("settings-page").is_none());

    click("settings-features", cx);
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("settings-page").is_none());
    assert_eq!(dismissals.get(), 0);
    cx.simulate_keystrokes("escape");
    assert_eq!(dismissals.get(), 1);
}

fn touch(steps: &[(gpui::TouchPhase, f32)], y: gpui::Pixels, cx: &mut gpui::VisualTestContext) {
    for (phase, x) in steps {
        let position = gpui::point(px(*x), y);
        cx.update(|window, cx| {
            let touch = gpui::TouchEvent { id: gpui::TouchId(1), phase: *phase, position, ..Default::default() };
            window.dispatch_event(gpui::PlatformInput::Touch(touch), cx);
        });
        cx.run_until_parked();
    }
}

fn swipe_back(cx: &mut gpui::VisualTestContext) {
    use gpui::TouchPhase::*;
    touch(&[(Started, 6.), (Moved, 40.), (Moved, 120.), (Ended, 120.)], px(420.), cx);
}

#[gpui::test]
fn a_finger_opens_a_choice_from_anywhere_in_its_row(cx: &mut TestAppContext) {
    let (_, cx) = open_embedded(390., 844., cx);
    click("settings-date-time", cx);
    cx.update(|_, cx| ui::InputMode::Touch.set(cx));
    cx.run_until_parked();
    let row = cx.debug_bounds("settings-row-TimeFormat").unwrap();
    touch(&[(gpui::TouchPhase::Started, 24.), (gpui::TouchPhase::Ended, 24.)], row.center().y, cx);
    assert!(cx.debug_bounds("bottom-sheet").is_some());
}

#[gpui::test]
fn a_swipe_goes_from_a_page_to_the_list(cx: &mut TestAppContext) {
    let (_, cx) = open_embedded(390., 844., cx);
    cx.update(|_, cx| ui::InputMode::Touch.set(cx));
    click("settings-more", cx);
    cx.update(|_, cx| ui::InputMode::Touch.set(cx));
    swipe_back(cx);
    assert!(cx.debug_bounds("settings-page").is_none());
    assert!(cx.debug_bounds("settings-appearance").is_some());
}

#[gpui::test]
fn a_wide_window_shows_settings_as_a_dialog_over_the_app(cx: &mut TestAppContext) {
    let (_, cx) = open_embedded(1280., 800., cx);
    let dialog = cx.debug_bounds("settings-dialog").unwrap();
    assert_eq!(dialog.size, size(px(super::WIDTH), px(super::HEIGHT)));
    assert_eq!(dialog.center(), gpui::point(px(640.), px(400.)));
    assert!(cx.debug_bounds("settings-page").is_some());
    assert!(cx.debug_bounds("settings-appearance").is_some());
}
