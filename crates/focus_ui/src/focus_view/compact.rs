//! The section in a compact window: the timer first, with the timers to start and the record of
//! past sessions each one tap behind it.

use ui::FloatingActionButton;

use super::*;

const FLOATING_MARGIN: Pixels = px(16.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pane {
    Timer,
    Timers,
    Records,
}

impl FocusView {
    /// From the timers or the records to the timer. False when it already shows.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.pane == Pane::Timer {
            return false;
        }
        self.show_pane(Pane::Timer, cx);
        window.focus(&self.focus_handle, cx);
        true
    }

    /// Back to the timer from wherever the section is, unless it waits for an answer.
    pub fn go_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_stats(cx);
        self.go_back(window, cx);
    }

    pub(super) fn show_pane(&mut self, pane: Pane, cx: &mut Context<Self>) {
        self.pane = pane;
        self.record_menu = None;
        self.timer_menu = None;
        self.picker = None;
        cx.notify();
    }

    pub(super) fn render_compact(
        &mut self,
        clock: String,
        label: SharedString,
        running: bool,
        paused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let pane = match self.pane {
            Pane::Timer => {
                self.update_dial(cx);
                self.render_timer_pane(clock, label, running, paused, window, cx)
            }
            Pane::Timers => self.render_timers_pane(cx),
            Pane::Records => self.render_records_pane(window, cx),
        };
        self.bind_focus_root(v_flex().relative().size_full(), cx)
            .bg(theme.colors().background)
            .text_color(theme.colors().text)
            .child(pane)
            .children(self.render_dialogs(window, cx))
            .into_any_element()
    }

    fn render_timer_pane(
        &self,
        clock: String,
        label: SharedString,
        running: bool,
        paused: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let strings = i18n::t(cx);
        let viewport = window.viewport_size();
        let diameter = (f32::from(viewport.height) * 0.38).min(f32::from(viewport.width) * 0.74).clamp(160., 340.);
        let picker = self
            .picker
            .as_ref()
            .map(|picker| PopoverAttachment::new(Placement::BelowCenter, self.render_picker(picker, cx)));
        let pane_button = |id: &'static str, icon: IconName, label: &'static str, pane: Pane, cx: &mut Context<Self>| {
            div().flex_none().test_id(move || id.to_owned()).child(
                IconButton::new(id, icon)
                    .aria_label(label)
                    .tooltip(Tooltip::text(label))
                    .on_click(cx.listener(move |this, _, _, cx| this.show_pane(pane, cx))),
            )
        };
        let header = h_flex()
            .relative()
            .flex_none()
            .mt(crate::title_bar::header_inset(window, cx))
            .h(px(60.))
            .px_2()
            .child(pane_button("focus-open-timers", IconName::List, strings.pomodoro, Pane::Timers, cx))
            .child(div().flex_1())
            .when(!running, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(self.render_mode_switch(LabelSize::Small, cx)),
                )
            })
            .child(pane_button("focus-open-records", IconName::History, strings.focus_record, Pane::Records, cx))
            .child(self.render_more_button("focus-page-more", cx));
        v_flex()
            .test_id(|| "focus-timer-pane".to_owned())
            .size_full()
            .child(header)
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_center()
                    .justify_center()
                    .gap_6()
                    .child(self.render_target(label, running, picker, cx))
                    .child(self.render_dial(diameter, clock))
                    .children(self.message.clone().map(|message| {
                        div()
                            .px_6()
                            .text_size(px(13.))
                            .text_center()
                            .text_color(Color::Muted.color(cx))
                            .child(message)
                    })),
            )
            .child(
                v_flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .pb_4()
                    .child(self.render_session_buttons(running, paused, cx).w_full().justify_center())
                    .child(self.render_white_noise_button("focus-page-white-noise", true, cx)),
            )
            .into_any_element()
    }

    fn render_timers_pane(&self, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        v_flex()
            .test_id(|| "focus-timers-pane".to_owned())
            .size_full()
            .relative()
            .child(self.render_pane_bar(strings.pomodoro, cx))
            .child(h_flex().flex_none().justify_center().pb_2().child(self.render_archive_tabs(cx)))
            .child(self.render_timer_list(FloatingActionButton::SIZE + FLOATING_MARGIN * 2., cx))
            .child(
                div().absolute().right(FLOATING_MARGIN).bottom(FLOATING_MARGIN).child(
                    FloatingActionButton::new("focus-add-timer", IconName::Plus, strings.add_timer)
                        .on_click(cx.listener(|this, _, window, cx| this.open_timer(None, window, cx))),
                ),
            )
            .into_any_element()
    }

    fn render_records_pane(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let records = self.render_record(strings, false, cx);
        let adding = self.record_menu == Some(RecordMenu::Add);
        v_flex()
            .test_id(|| "focus-records-pane".to_owned())
            .size_full()
            .relative()
            .child(self.render_pane_bar(strings.focus_record, cx).child(self.render_record_more(cx)))
            .child(
                v_scroll(
                    "focus-records-scroll",
                    v_flex()
                        .id("focus-records")
                        .px_4()
                        .pb(FloatingActionButton::SIZE + FLOATING_MARGIN * 2.)
                        .child(self.render_overview(strings, window, cx))
                        .children(self.message.clone().map(|message| {
                            div().pt_2().text_size(px(13.)).text_color(Color::Muted.color(cx)).child(message)
                        }))
                        .when(records.is_empty(), |el| {
                            el.child(div().w_full().py_6().child(EmptyState::new(IconName::Timer, strings.focus_no_record)))
                        })
                        .children(records),
                )
                .flex_1()
                .min_h_0(),
            )
            .child(
                div()
                    .absolute()
                    .right(FLOATING_MARGIN)
                    .bottom(FLOATING_MARGIN)
                    .child(
                        FloatingActionButton::new("focus-add-record", IconName::Plus, strings.focus_add_record)
                            .on_click(cx.listener(|this, _, _, cx| this.set_record_menu(Some(RecordMenu::Add), cx))),
                    )
                    .when(adding, |el| {
                        el.child(PopoverAttachment::new(Placement::AboveRight, self.render_record_menu(RecordMenu::Add, cx)))
                    }),
            )
            .into_any_element()
    }

    fn render_pane_bar(&self, title: &'static str, cx: &mut Context<Self>) -> Div {
        let strings = i18n::t(cx);
        div()
            .flex()
            .items_center()
            .flex_none()
            .h(px(60.))
            .px_2()
            .gap_1()
            .child(
                div().flex_none().test_id(|| "focus-pane-back".to_owned()).child(
                    IconButton::new("focus-pane-back", IconName::ChevronLeft)
                        .aria_label(strings.back)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.go_back(window, cx);
                        })),
                ),
            )
            .child(div().flex_1().min_w_0().child(Label::new(title).weight(FontWeight::BOLD).truncate()))
    }
}
