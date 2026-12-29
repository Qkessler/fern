//! The strip over the tabs for what the user has to know about saving and syncing.

use gpui::{Entity, SharedString};
use ui::prelude::*;
use ui::tokens::{row_height, spacing};

use crate::storage::SaveState;
use crate::sync::Sync;
use crate::sync_state::{self, OpenForm};

pub struct AttentionBar {
    sync: Entity<Sync>,
    open_form: OpenForm,
}

impl AttentionBar {
    pub fn new(sync: Entity<Sync>, open_form: OpenForm, cx: &mut Context<Self>) -> Self {
        cx.observe(&sync, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<SaveState>(|_, cx| cx.notify()).detach();
        Self { sync, open_form }
    }
}

impl Render for AttentionBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let message = sync_state::message(self.sync.read(cx), cx);
        let action = sync_state::action(&self.sync, self.open_form.clone(), cx);
        let colors = cx.theme().colors();
        h_flex()
            .test_id(|| "sync-bar".to_owned())
            .w_full()
            .min_h(touch_size(row_height::SM, cx))
            .px(spacing::LG)
            .gap(spacing::SM)
            .border_t_1()
            .border_color(colors.border)
            .bg(colors.surface_background)
            .child(Icon::new(message.icon).size(IconSize::Small).color(message.color))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .py(spacing::XS)
                    .text_size(LabelSize::Small.pixels())
                    .text_color(message.color.color(cx))
                    .child(SharedString::from(message.text)),
            )
            .child(
                div()
                    .flex_none()
                    .test_id(|| "sync-action".to_owned())
                    .child(action.size(ButtonSize::Sm).variant(ButtonVariant::Ghost)),
            )
    }
}
