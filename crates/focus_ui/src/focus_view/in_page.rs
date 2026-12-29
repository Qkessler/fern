//! Focus in a browser's page. The system suspends a page in the background and may discard it, so
//! the running timer is kept in the store and catches up with the time the page has missed. A page
//! has no windows of its own either, so what the desktop asks in one shows over the section.

use serde::{Deserialize, Serialize};

use super::*;

#[cfg(test)]
mod tests;

const RUNNING_SETTING: &str = "focus_running";

#[derive(Default)]
pub(super) struct Page {
    kept: Option<KeptTimer>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct KeptTimer {
    timer: FocusTimer,
    task: Option<FocusTarget>,
    on_break: Option<BreakKind>,
    continuation: Option<(Option<FocusTarget>, i64)>,
    completed_in_chain: usize,
    cycle: FocusCycle,
}

impl FocusView {
    /// For a view in a browser's page. Takes up the timer that ran when the page was last open.
    pub fn run_in_page(&mut self, cx: &mut Context<Self>) {
        let kept = self.read_kept_timer();
        self.page = Some(Page { kept: kept.clone() });
        if let Some(kept) = kept {
            self.start_timer(kept.task, kept.on_break, kept.timer, cx);
            self.continuation = kept.continuation;
            self.completed_in_chain = kept.completed_in_chain;
            self.cycle = kept.cycle;
            self.tick(cx);
            self.keep_timer();
        }
        cx.observe_self(|this, _| this.keep_timer()).detach();
        cx.notify();
    }

    pub(super) fn in_page(&self) -> bool {
        self.page.is_some()
    }

    fn read_kept_timer(&self) -> Option<KeptTimer> {
        let saved = self.store.setting(RUNNING_SETTING).ok().flatten().filter(|saved| !saved.is_empty())?;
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
}
