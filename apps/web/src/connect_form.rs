//! Asks for the server's token and passphrase: on the first visit, and when the server refuses them.

use desktop_common::text_input::{Cancelled, Mode, Submitted, TextInput};
use fern_core::sync::SyncConfig;
use gpui::{Entity, EventEmitter, Focusable as _, Subscription, Task, img};
use ui::prelude::*;
use ui::{adaptive, tokens::spacing};

use crate::sync::{Problem, Sync};

const FORM_WIDTH: Pixels = px(380.);
const LOGO_SIZE: Pixels = px(56.);

/// The form is done: the server accepted the settings, or the user put it off.
pub struct Closed;

impl EventEmitter<Closed> for ConnectForm {}

pub struct ConnectForm {
    sync: Entity<Sync>,
    token: Entity<TextInput>,
    passphrase: Entity<TextInput>,
    problem: Option<Problem>,
    connecting: Option<Task<()>>,
    /// Whether it changes a connection rather than making the first one.
    changes: bool,
    _inputs: Vec<Subscription>,
}

impl ConnectForm {
    pub fn new(sync: Entity<Sync>, problem: Option<Problem>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let saved = sync.read(cx).config();
        let changes = saved.is_some();
        let SyncConfig { token, passphrase, .. } = saved.unwrap_or_default();
        let strings = fern_i18n::t(cx);
        let mut secret = |placeholder: &'static str, value: String| {
            let input = cx.new(|cx| {
                let mut input = TextInput::new(Mode::SingleLine, placeholder, cx).masked();
                input.set_text(value, cx);
                input
            });
            let submitted = cx.subscribe_in(&input, window, |this, _, _: &Submitted, window, cx| this.connect(window, cx));
            let cancelled = cx.subscribe(&input, |_, _, _: &Cancelled, cx| cx.emit(Closed));
            (input, [submitted, cancelled])
        };
        let (token, token_events) = secret("FERN_TOKEN", token);
        let (passphrase, passphrase_events) = secret(strings.sync_passphrase_placeholder, passphrase);
        window.focus(&token.focus_handle(cx), cx);
        let inputs = token_events.into_iter().chain(passphrase_events).collect();
        Self { sync, token, passphrase, problem, connecting: None, changes, _inputs: inputs }
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let token = self.token.read(cx).text().trim().to_owned();
        if token.is_empty() || self.connecting.is_some() {
            window.focus(&self.token.focus_handle(cx), cx);
            return;
        }
        let passphrase = self.passphrase.read(cx).text().to_owned();
        self.problem = None;
        let answer = self.sync.update(cx, |sync, cx| sync.connect(token, passphrase, cx));
        self.connecting = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            this.update_in(cx, |this, window, cx| {
                this.connecting = None;
                match answer {
                    Ok(()) => {
                        desktop_common::touch_keyboard::dismiss(window, cx);
                        cx.emit(Closed);
                    }
                    Err(problem) => this.problem = Some(problem),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn render_field(&self, id: &'static str, label: &'static str, input: &Entity<TextInput>, cx: &App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let focus = input.focus_handle(cx);
        v_flex().gap(spacing::XS).child(Label::new(label).size(LabelSize::Small).color(Color::Muted)).child(
            h_flex()
                .test_id(move || id.to_owned())
                .h(touch_size(tokens::row_height::DEFAULT, cx))
                .px(spacing::MD)
                .rounded(tokens::radius::MD)
                .border_1()
                .border_color(colors.border)
                .bg(colors.surface_background)
                .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| window.focus(&focus, cx))
                .child(div().flex_1().min_w_0().child(input.clone())),
        )
    }
}

impl Render for ConnectForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let strings = fern_i18n::t(cx);
        let connecting = self.connecting.is_some();
        let problem = self.problem.as_ref().map(|problem| match problem {
            Problem::Offline => strings.web_unreachable.to_owned(),
            other => other.message(strings),
        });
        let form = v_flex()
            .w_full()
            .max_w(FORM_WIDTH)
            .gap(spacing::LG)
            .child(img("icon/web/icon-192.png").size(LOGO_SIZE).rounded(tokens::radius::XL))
            .child(
                v_flex()
                    .gap(spacing::SM)
                    .child(div().text_size(LabelSize::Large.pixels()).font_weight(gpui::FontWeight::BOLD).child(strings.web_connect_title))
                    .child(div().text_color(cx.theme().colors().text_muted).child(strings.web_connect_hint)),
            )
            .child(self.render_field("connect-token", strings.sync_token, &self.token, cx))
            .child(self.render_field("connect-passphrase", strings.sync_passphrase, &self.passphrase, cx))
            .children(problem.map(|message| {
                div()
                    .test_id(|| "connect-problem".to_owned())
                    .text_color(cx.theme().status().error)
                    .child(message)
            }))
            .child(
                v_flex()
                    .gap(spacing::SM)
                    .child(
                        div().w_full().test_id(|| "connect-submit".to_owned()).child(
                            Button::new("connect", if connecting { strings.web_connecting } else { strings.web_connect })
                                .variant(ButtonVariant::Primary)
                                .full_width()
                                .disabled(connecting)
                                .on_click(cx.listener(|this, _, window, cx| this.connect(window, cx))),
                        ),
                    )
                    .child(
                        div().w_full().test_id(|| "connect-later".to_owned()).child(
                            Button::new("connect-later", if self.changes { strings.cancel } else { strings.web_connect_later })
                                .variant(ButtonVariant::Ghost)
                                .full_width()
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed))),
                        ),
                    ),
            );
        div()
            .id("connect-form")
            .size_full()
            .overflow_y_scroll()
            .pt(adaptive::covered_top(window))
            .pb(adaptive::covered_bottom(window))
            .child(
                v_flex()
                    .min_h_full()
                    .w_full()
                    .items_center()
                    .justify_center()
                    .px(spacing::XXL)
                    .py(spacing::XL)
                    .text_size(LabelSize::Default.pixels())
                    .child(form),
            )
    }
}
