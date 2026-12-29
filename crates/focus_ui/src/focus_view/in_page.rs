//! Focus in a browser's page. The system suspends a page in the background and may discard it, so
//! the running timer is kept in the store and catches up with the time the page has missed. A page
//! has no windows of its own either, so what the desktop asks in one shows over the section.

use serde::{Deserialize, Serialize};

use ui::{Button, ButtonVariant, WidthClass};

use super::focus_controls::{FinishAnswer, FinishQuestion};
use super::focus_review::FocusReview;
use super::panel::Panel;
use super::*;

#[cfg(test)]
mod tests;

const RUNNING_SETTING: &str = "focus_running";

#[derive(Default)]
pub(super) struct Page {
    kept: Option<KeptTimer>,
    /// What ending the session asks, and the review of a long stopwatch, while they show.
    pub(super) question: Option<FinishQuestion>,
    pub(super) review: Option<Entity<FocusReview>>,
    /// Set while either shows: whether the timer was paused before. A page that was discarded
    /// meanwhile asks again.
    pub(super) asked: Option<bool>,
    /// What was picked while another session ran. It starts once that one is ended.
    pub(super) next: Option<Start>,
}

pub(super) type Start = Box<dyn FnOnce(&mut FocusView, &mut Context<FocusView>)>;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct KeptTimer {
    timer: FocusTimer,
    task: Option<FocusTarget>,
    on_break: Option<BreakKind>,
    continuation: Option<(Option<FocusTarget>, i64)>,
    completed_in_chain: usize,
    cycle: FocusCycle,
    #[serde(default)]
    asked: Option<bool>,
}

impl FocusView {
    /// For a view in a browser's page. Takes up the timer that ran when the page was last open.
    pub fn run_in_page(&mut self, cx: &mut Context<Self>) {
        let kept = self.read_kept_timer();
        self.page = Some(Page { asked: kept.as_ref().and_then(|kept| kept.asked), kept: kept.clone(), ..Default::default() });
        if let Some(kept) = kept {
            self.start_timer(kept.task, kept.on_break, kept.timer, cx);
            self.continuation = kept.continuation;
            self.completed_in_chain = kept.completed_in_chain;
            self.cycle = kept.cycle;
            self.tick(cx);
            if self.reached_stopwatch_limit(now_ms()) {
                self.message = Some(i18n::t(cx).focus_limit_notice.to_owned());
            }
            self.keep_timer();
        }
        cx.observe_self(|this, _| this.keep_timer()).detach();
        cx.notify();
    }

    pub(super) fn in_page(&self) -> bool {
        self.page.is_some()
    }

    /// Records what ended while the page was suspended, before a tap that is quicker than the next
    /// tick acts on it. True when something had ended.
    pub(super) fn catch_up(&mut self, cx: &mut Context<Self>) -> bool {
        let ended = self.in_page() && self.due_completion(now_ms()).is_some();
        if ended {
            self.tick(cx);
        }
        ended
    }

    /// Asks again what a discarded page was asking.
    pub(super) fn resume_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(paused) = self.page.as_ref().and_then(|page| page.asked).filter(|_| !self.finish_prompt) else { return };
        let view = cx.entity();
        window.defer(cx, move |window, cx| {
            view.update(cx, |this, cx| {
                if !this.finish_prompt {
                    this.ask_finish(paused, window, cx);
                }
            });
        });
    }

    pub(super) fn start_next_pick(&mut self, cx: &mut Context<Self>) {
        if let Some(start) = self.page.as_mut().and_then(|page| page.next.take()) {
            start(self, cx);
        }
    }

    pub(super) fn forget_question(&mut self) {
        if let Some(page) = self.page.as_mut() {
            page.asked = None;
            page.question = None;
        }
    }

    fn read_kept_timer(&self) -> Option<KeptTimer> {
        let saved = self
            .store
            .setting(RUNNING_SETTING)
            .inspect_err(|err| {
                desktop_common::logging::log_error("focus_ui", format!("failed to read the running timer: {err:#}"));
            })
            .ok()
            .flatten()
            .filter(|saved| !saved.is_empty())?;
        serde_json::from_str(&saved)
            .inspect_err(|err| {
                desktop_common::logging::log_error("focus_ui", format!("failed to read the running timer: {err}"));
            })
            .ok()
    }

    /// Writes only what changed: each write saves the browser's whole database.
    fn keep_timer(&mut self) {
        let running = self.running.as_ref().map(|running| KeptTimer {
            timer: running.timer,
            task: running.task.clone(),
            on_break: running.on_break,
            continuation: self.continuation.clone(),
            completed_in_chain: self.completed_in_chain,
            cycle: self.cycle,
            asked: self.page.as_ref().and_then(|page| page.asked),
        });
        let Some(page) = self.page.as_mut().filter(|page| page.kept != running) else { return };
        let saved = running.as_ref().map_or(Ok(String::new()), serde_json::to_string);
        match saved.map_err(anyhow::Error::from).and_then(|saved| self.store.set_setting(RUNNING_SETTING, &saved)) {
            Ok(()) => page.kept = running,
            Err(err) => {
                desktop_common::logging::log_error("focus_ui", format!("failed to keep the running timer: {err:#}"));
            }
        }
    }

    pub(super) fn forget_review(&mut self) {
        self.review_window = None;
        self.forget_question();
        if let Some(page) = self.page.as_mut() {
            page.review = None;
        }
    }

    /// Lets the session go on, as a tap beside the question does.
    pub(super) fn dismiss_finish(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.page.as_mut() else { return };
        if let Some(question) = page.question.take() {
            self.answer_finish(question, FinishAnswer::Continue, cx);
        } else if let Some(review) = page.review.clone() {
            // The review tells this view how it ended.
            cx.defer(move |cx| review.update(cx, |review, cx| review.go_on(cx)));
        }
    }

    pub(super) fn render_finish(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let page = self.page.as_ref()?;
        let content = match (&page.review, page.question) {
            (Some(review), _) => review.clone().into_any_element(),
            (None, Some(question)) => self.render_question(question, window, cx),
            (None, None) => return None,
        };
        let dismiss = self.dismiss_panel(Self::dismiss_finish, cx);
        Some(Panel::new("focus-finish", window).on_dismiss(dismiss).child(content).into_any_element())
    }

    fn render_question(&self, question: FinishQuestion, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let (title, detail) = question.text(strings);
        let compact = WidthClass::of(window) == WidthClass::Compact;
        let buttons = question.answers(strings).into_iter().map(|(answer, label)| {
            let (id, variant) = match answer {
                FinishAnswer::End => ("focus-finish-end", ButtonVariant::Primary),
                FinishAnswer::Discard => ("focus-finish-discard", ButtonVariant::Secondary),
                FinishAnswer::Continue => ("focus-finish-continue", ButtonVariant::Secondary),
            };
            let button = Button::new(id, label).variant(variant).on_click(cx.listener(move |this, _, _, cx| {
                if this.page.as_mut().is_some_and(|page| page.question.take().is_some()) {
                    this.answer_finish(question, answer, cx);
                }
            }));
            let button = if compact { button.full_width() } else { button };
            div().test_id(move || id.to_owned()).child(button)
        });
        v_flex()
            .test_id(|| "focus-finish-question".to_owned())
            .w_full()
            .gap_4()
            .child(
                v_flex()
                    .gap_1()
                    .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_size(px(13.)).text_color(Color::Muted.color(cx)).child(detail)),
            )
            .child(
                // The main answer comes first from the thumb and from the right.
                div()
                    .flex()
                    .gap_2()
                    .map(|el| if compact { el.flex_col() } else { el.flex_row_reverse() })
                    .children(buttons),
            )
            .into_any_element()
    }
}
