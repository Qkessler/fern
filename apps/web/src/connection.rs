//! Settings → Data & Sync in a browser: how the last sync went and the connection's settings.

use gpui::{Entity, SharedString};
use ui::TouchHighlight;
use ui::prelude::*;
use ui::tokens::{radius, row_height, spacing};

use crate::storage::SaveState;
use crate::sync::{Problem, Sync, SyncState};
use crate::sync_state::{self, OpenForm};

pub struct Connection {
    sync: Entity<Sync>,
    open_form: OpenForm,
}

impl Connection {
    pub fn new(sync: Entity<Sync>, open_form: OpenForm, cx: &mut Context<Self>) -> Self {
        cx.observe(&sync, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<SaveState>(|_, cx| cx.notify()).detach();
        Self { sync, open_form }
    }
}

impl Render for Connection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let strings = fern_i18n::t(cx);
        let sync = self.sync.read(cx);
        let connected = *sync.state() != SyncState::Off;
        // The action already leads to the form then.
        let form_is_the_action = !connected || sync.problem().is_some_and(Problem::is_about_credentials);
        let message = sync_state::message(sync, cx);
        let action = sync_state::action(&self.sync, self.open_form.clone(), cx);
        let open_form = self.open_form.clone();
        let colors = cx.theme().colors();
        let row = || h_flex().min_h(touch_size(row_height::TASK, cx)).px(spacing::LG).gap(spacing::MD);
        v_flex()
            .gap(spacing::SM)
            .child(Label::new(strings.sync).size(LabelSize::Small).color(Color::Muted))
            .child(
                v_flex()
                    .rounded(radius::LG)
                    .bg(colors.surface_background)
                    .child(
                        row()
                            .test_id(|| "connection-state".to_owned())
                            .child(Icon::new(message.icon).size(IconSize::Small).color(message.color))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .py(spacing::SM)
                                    .text_color(message.color.color(cx))
                                    .child(SharedString::from(message.text)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .py(spacing::SM)
                                    .test_id(|| "connection-action".to_owned())
                                    .child(action.size(ButtonSize::Sm).variant(ButtonVariant::Secondary)),
                            ),
                    )
                    .when(!form_is_the_action, |group| {
                        group.child(Divider::horizontal()).child(
                            row()
                                .id("connection-change")
                                .test_id(|| "connection-change".to_owned())
                                .relative()
                                .cursor_pointer()
                                .child(TouchHighlight::new("press"))
                                .on_click(move |_, window, cx| open_form(None, window, cx))
                                .child(div().flex_1().min_w_0().child(Label::new(strings.web_change_connection).truncate()))
                                .child(Icon::new(IconName::ChevronRight).size(IconSize::Small).color(Color::Muted)),
                        )
                    }),
            )
            .child(
                div()
                    .px(spacing::XS)
                    .text_size(LabelSize::Small.pixels())
                    .text_color(colors.text_muted)
                    .child(strings.web_connect_hint),
            )
    }
}
