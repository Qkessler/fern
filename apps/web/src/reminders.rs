//! Reminders while the page is open. They show in the app: a page can't do more in the background.

use std::rc::Rc;
use std::time::Duration;

use app_shell::AppShell;
use app_shell::notices::{Notice, fired};
use chrono::{Local, NaiveDateTime};
use desktop_common::logging::ResultExt as _;
use fern_core::Store;
use gpui::Context;

const CHECK_EVERY: Duration = Duration::from_secs(20);
const CHECKED_AT: &str = "reminders_checked_at";
const STAMP_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

pub fn start(store: Rc<Store>, cx: &mut Context<AppShell>) {
    cx.spawn(async move |shell, cx| {
        let mut last = Local::now().naive_local();
        let missed = checked_at(&store).map(|before| fired(&store, before, last)).unwrap_or_default();
        note_checked(&store, last);
        if shell.update(cx, |shell, cx| shell.add_notices(missed, cx)).is_err() {
            return;
        }
        loop {
            cx.background_executor().timer(CHECK_EVERY).await;
            let now = Local::now().naive_local();
            let notices = fired(&store, last, now);
            last = now;
            // Each write saves the whole database, so an uneventful check leaves none.
            if !notices.is_empty() {
                note_checked(&store, now);
            }
            if shell.update(cx, |shell, cx| show(shell, notices, cx)).is_err() {
                return;
            }
        }
    })
    .detach();
}

fn show(shell: &mut AppShell, notices: Vec<Notice>, cx: &mut Context<AppShell>) {
    if !notices.is_empty() {
        shell.add_notices(notices.clone(), cx);
        shell.push_active_alerts(notices, cx);
    }
}

fn checked_at(store: &Store) -> Option<NaiveDateTime> {
    let stamp = store.setting(CHECKED_AT).log_err("reminders").flatten()?;
    NaiveDateTime::parse_from_str(&stamp, STAMP_FORMAT).ok()
}

fn note_checked(store: &Store, at: NaiveDateTime) {
    store.set_setting(CHECKED_AT, &at.format(STAMP_FORMAT).to_string()).log_err("reminders");
}
