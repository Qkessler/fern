//! Reminders that fired, for the bell and for the banners over the window.

use chrono::NaiveDateTime;
use fern_core::{Id, Store, reminder};
use fern_i18n as i18n;

/// What a reminder is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Task(Id),
    Habit(Id),
    Countdown(Id),
}

/// Actions offered on a reminder notification (both OS toast and in-app banner/bell).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeAction {
    Snooze,
    Snooze5m,
    Snooze15m,
    Snooze1h,
    Complete,
    Dismiss,
    CheckIn,
    Record,
    PlusOne,
}

/// How long default "Snooze" puts a habit reminder off.
pub const SNOOZE_MINUTES: i64 = 15;

impl NoticeAction {
    pub fn for_task() -> &'static [NoticeAction] {
        &[
            NoticeAction::Snooze5m,
            NoticeAction::Snooze15m,
            NoticeAction::Snooze1h,
            NoticeAction::Complete,
        ]
    }

    pub fn for_countdown() -> &'static [NoticeAction] {
        &[NoticeAction::Dismiss]
    }

    pub fn for_habit(has_goal: bool) -> &'static [NoticeAction] {
        if has_goal {
            &[NoticeAction::Snooze, NoticeAction::Record, NoticeAction::PlusOne]
        } else {
            &[NoticeAction::Snooze, NoticeAction::CheckIn]
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            NoticeAction::Snooze => "snooze",
            NoticeAction::Snooze5m => "snooze-5m",
            NoticeAction::Snooze15m => "snooze-15m",
            NoticeAction::Snooze1h => "snooze-1h",
            NoticeAction::Complete => "complete",
            NoticeAction::Dismiss => "dismiss",
            NoticeAction::CheckIn => "check-in",
            NoticeAction::Record => "record",
            NoticeAction::PlusOne => "plus-one",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        [
            NoticeAction::Snooze,
            NoticeAction::Snooze5m,
            NoticeAction::Snooze15m,
            NoticeAction::Snooze1h,
            NoticeAction::Complete,
            NoticeAction::Dismiss,
            NoticeAction::CheckIn,
            NoticeAction::Record,
            NoticeAction::PlusOne,
        ]
        .into_iter()
        .find(|action| action.key() == key)
    }

    pub fn label(self, strings: &'static i18n::Strings) -> &'static str {
        match self {
            NoticeAction::Snooze => strings.snooze,
            NoticeAction::Snooze5m => strings.snooze_5m,
            NoticeAction::Snooze15m => strings.snooze_15m,
            NoticeAction::Snooze1h => strings.snooze_1h,
            NoticeAction::Complete => strings.mark_done,
            NoticeAction::Dismiss => strings.dismiss,
            NoticeAction::CheckIn => strings.check_in,
            NoticeAction::Record => strings.habit_record,
            NoticeAction::PlusOne => "+1",
        }
    }
}

/// What a click on a desktop notification asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Open,
    Action(NoticeAction),
}

/// A reminder that fired.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub target: Target,
    pub title: String,
    pub at: NaiveDateTime,
    pub constant: bool,
    /// Cached `habit.goal.is_some()` for `Target::Habit` so `render()` never queries SQLite.
    pub has_goal: bool,
}

impl Notice {
    /// The actions offered for this notice without hitting the database.
    pub fn actions(&self) -> &'static [NoticeAction] {
        match self.target {
            Target::Task(_) => NoticeAction::for_task(),
            Target::Countdown(_) => NoticeAction::for_countdown(),
            Target::Habit(_) => NoticeAction::for_habit(self.has_goal),
        }
    }
}

/// The bell's notifications, newest first, and how many are unread.
#[derive(Default)]
pub struct Notices {
    pub items: Vec<Notice>,
    pub unread: usize,
}

impl Notices {
    pub fn push(&mut self, mut new: Vec<Notice>) {
        new.sort_by_key(|n| std::cmp::Reverse(n.at));
        self.unread += new.len();
        self.items.splice(0..0, new);
    }

    pub fn mark_read(&mut self) {
        self.unread = 0;
    }
}

/// List IDs whose tasks should not fire reminders: lists that are archived or completed
/// directly or transitively via an ancestor. Active lists with `in_smart_lists == false`
/// remain eligible for reminders.
pub fn reminder_suppressed_list_ids(store: &Store) -> std::collections::HashSet<fern_core::Id> {
    let lists = store.lists().unwrap_or_default();
    let tree = fern_core::ListTree::build(&lists);
    let mut suppressed = std::collections::HashSet::new();
    for list in &lists {
        if list.archived || list.completed_at.is_some() {
            suppressed.insert(list.id);
            for desc in tree.descendants(list.id) {
                suppressed.insert(desc.id);
            }
        }
    }
    suppressed
}

/// The setting with the last time reminders were checked, to find the ones missed in between.
pub const CHECKED_AT: &str = "reminders_checked_at";
pub const STAMP_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

pub fn checked_at(store: &Store) -> Option<NaiveDateTime> {
    let stamp = store.setting(CHECKED_AT).ok().flatten()?;
    NaiveDateTime::parse_from_str(&stamp, STAMP_FORMAT).ok()
}

/// Reminders of open tasks, of habits not yet done that day and of countdowns, firing in
/// `(after, until]`.
pub fn fired(store: &Store, after: NaiveDateTime, until: NaiveDateTime) -> Vec<Notice> {
    let suppressed = reminder_suppressed_list_ids(store);
    let tasks: Vec<_> = store
        .tasks()
        .unwrap_or_default()
        .into_iter()
        .filter(|task| !task.list_id.is_some_and(|l| suppressed.contains(&l)))
        .collect();
    let mut notices: Vec<Notice> = reminder::due_between(&tasks, after, until)
        .into_iter()
        .map(|(task, at)| Notice {
            target: Target::Task(task.id),
            title: task.title.clone(),
            at,
            constant: task.constant_reminder,
            has_goal: false,
        })
        .collect();
    let habits = store.habits().unwrap_or_default();
    let done = store.all_habit_done_dates().unwrap_or_default();
    notices.extend(
        fern_core::habit::reminders_between(&habits, &done, after, until)
            .into_iter()
            .map(|(habit, at)| Notice {
                target: Target::Habit(habit.id),
                title: habit.name.clone(),
                at,
                constant: habit.constant_reminder,
                has_goal: habit.goal.is_some(),
            }),
    );
    let countdowns = store.countdowns().unwrap_or_default();
    notices.extend(
        fern_core::countdown::reminders_between(&countdowns, after, until)
            .into_iter()
            .map(|(countdown, at)| Notice {
                target: Target::Countdown(countdown.id),
                title: countdown.name.clone(),
                at,
                constant: countdown.constant_reminder,
                has_goal: false,
            }),
    );
    let snoozes = store.habit_snoozes().unwrap_or_default();
    notices.extend(
        fern_core::habit::snoozed_between(&habits, &done, &snoozes, after, until)
            .into_iter()
            .map(|(habit, at)| Notice {
                target: Target::Habit(habit.id),
                title: habit.name.clone(),
                at,
                constant: habit.constant_reminder,
                has_goal: habit.goal.is_some(),
            }),
    );
    notices
}
