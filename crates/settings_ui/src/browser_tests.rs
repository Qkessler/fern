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
