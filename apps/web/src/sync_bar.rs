//! The strip under the tasks that says whether they are saved and in sync, and what to do if not.

use gpui::Entity;
use ui::prelude::*;
use ui::tokens::{row_height, spacing};

use crate::storage::SaveState;
use crate::sync::{Problem, Sync, SyncState};

/// The user wants to change the connection.
pub type OpenForm = Box<dyn Fn(Option<Problem>, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct SyncBar {
    sync: Entity<Sync>,
    /// Kept free at the bottom, for the home indicator.
    inset: Pixels,
    open_form: OpenForm,
}

impl SyncBar {
    pub fn new(sync: Entity<Sync>, inset: Pixels, open_form: OpenForm) -> Self {
        Self { sync, inset, open_form }
    }
}

impl RenderOnce for SyncBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let strings = fern_i18n::t(cx);
        let state = self.sync.read(cx).state().clone();
        let save_error = match cx.try_global::<SaveState>() {
            Some(SaveState::Failed(error)) => Some(strings.web_save_failed.replace("{error}", error)),
            _ => None,
        };
        let problem = match &state {
            SyncState::Failed(problem) => Some(problem.clone()),
            _ => None,
        };
        let (icon, color, message) = match (&save_error, &state) {
            (Some(error), _) => (IconName::CircleAlert, Color::Error, error.clone()),
            (_, SyncState::Off) => (IconName::RefreshCw, Color::Muted, strings.web_sync_off.to_owned()),
            (_, SyncState::Running) => (IconName::RefreshCw, Color::Muted, strings.sync_running.to_owned()),
            (_, SyncState::Done(finished)) => {
                (IconName::CircleCheck, Color::Muted, strings.sync_done.replace("{time}", &finished.format("%H:%M").to_string()))
            }
            (_, SyncState::Failed(Problem::Offline)) => {
                (IconName::CircleAlert, Color::Warning, strings.web_offline.to_owned())
            }
            (_, SyncState::Failed(problem)) => (IconName::CircleAlert, Color::Error, problem.message(strings)),
        };
        let sync = self.sync.clone();
        let open_form = self.open_form;
        let action = match problem.as_ref() {
            Some(Problem::LoginExpired) => Button::new("sync-sign-in", strings.web_sign_in)
                .on_click(move |_, _, cx| sync.update(cx, |sync, cx| sync.sign_in(cx))),
            _ if state == SyncState::Off || problem.as_ref().is_some_and(Problem::is_about_credentials) => {
                Button::new("sync-connect", strings.web_connect)
                    .on_click(move |_, window, cx| open_form(problem.clone(), window, cx))
            }
            _ => Button::new("sync-now", strings.cloud_sync_now)
                .disabled(state == SyncState::Running)
                .on_click(move |_, _, cx| sync.update(cx, |sync, cx| sync.sync_now(cx))),
        };
        let colors = cx.theme().colors();
        div()
            .flex_none()
            .w_full()
            .pb(self.inset)
            .border_t_1()
            .border_color(colors.border)
            .bg(colors.background)
            .test_id(|| "sync-bar".to_owned())
            .child(
                h_flex()
                    .min_h(touch_size(row_height::SM, cx))
                    .px(spacing::LG)
                    .gap(spacing::SM)
                    .child(Icon::new(icon).size(IconSize::Small).color(color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py(spacing::XS)
                            .text_size(LabelSize::Small.pixels())
                            .text_color(color.color(cx))
                            .child(message),
                    )
                    .child(
                        div().flex_none().test_id(|| "sync-action".to_owned()).child(
                            action.size(ButtonSize::Sm).variant(ButtonVariant::Ghost),
                        ),
                    ),
            )
    }
}
