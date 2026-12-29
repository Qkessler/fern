//! What to say about saving and syncing, and what the user can do about it. The bar over the tabs
//! and the connection in Settings both show it.

use desktop_common::calendar::format_time;
use desktop_common::sync::SyncStatus;
use gpui::Entity;
use ui::prelude::*;

use crate::storage::SaveState;
use crate::sync::{Problem, Sync, SyncState};

/// The user wants to change the connection.
pub type OpenForm = std::rc::Rc<dyn Fn(Option<Problem>, &mut Window, &mut App)>;

pub struct Message {
    pub icon: IconName,
    pub color: Color,
    pub text: String,
}

pub fn save_error(cx: &App) -> Option<String> {
    match cx.try_global::<SaveState>() {
        Some(SaveState::Failed(error)) => Some(fern_i18n::t(cx).web_save_failed.replace("{error}", error)),
        _ => None,
    }
}

/// Whether the user has to know now. Being offline is fine until an edit waits for the connection.
pub fn needs_attention(sync: &Sync, cx: &App) -> bool {
    save_error(cx).is_some()
        || match sync.problem() {
            Some(Problem::Offline) => sync.has_unsent_changes(),
            problem => problem.is_some(),
        }
}

pub fn message(sync: &Sync, cx: &App) -> Message {
    let strings = fern_i18n::t(cx);
    if let Some(text) = save_error(cx) {
        return Message { icon: IconName::CircleAlert, color: Color::Error, text };
    }
    if let Some(problem) = sync.problem() {
        let color = if *problem == Problem::Offline { Color::Warning } else { Color::Error };
        return Message { icon: IconName::CircleAlert, color, text: problem.message(strings) };
    }
    let (icon, text) = match sync.state() {
        SyncState::Off => (IconName::RefreshCw, strings.web_sync_off.to_owned()),
        SyncState::Done(at) => {
            (IconName::CircleCheck, strings.sync_done.replace("{time}", &format_time(at.time(), strings, cx)))
        }
        SyncState::Running | SyncState::Failed(_) => (IconName::RefreshCw, strings.sync_running.to_owned()),
    };
    Message { icon, color: Color::Muted, text }
}

/// For the shell's own sync button. None while there is no connection.
pub fn status(sync: &Sync, cx: &App) -> Option<SyncStatus> {
    match sync.state() {
        SyncState::Off => None,
        SyncState::Running => Some(SyncStatus::Running),
        SyncState::Done(at) => Some(SyncStatus::Done(at.naive_local())),
        SyncState::Failed(problem) => Some(SyncStatus::Failed(problem.message(fern_i18n::t(cx)))),
    }
}

/// What helps in the current state: signing in, the connection form or trying again.
pub fn action(sync: &Entity<Sync>, open_form: OpenForm, cx: &App) -> Button {
    let strings = fern_i18n::t(cx);
    let current = sync.read(cx);
    let running = *current.state() == SyncState::Running;
    let problem = current.problem().cloned();
    let sync = sync.clone();
    match problem {
        Some(Problem::LoginExpired) => Button::new("sync-sign-in", strings.web_sign_in)
            .on_click(move |_, _, cx| sync.update(cx, |sync, cx| sync.sign_in(cx))),
        problem if *current.state() == SyncState::Off || problem.as_ref().is_some_and(Problem::is_about_credentials) => {
            Button::new("sync-connect", strings.web_connect)
                .on_click(move |_, window, cx| open_form(problem.clone(), window, cx))
        }
        _ => Button::new("sync-now", strings.cloud_sync_now)
            .disabled(running)
            .on_click(move |_, _, cx| sync.update(cx, |sync, cx| sync.sync_now(cx))),
    }
}
