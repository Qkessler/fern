//! `window.__fernTest`, which lets browser scenarios find elements and read the store. It can't
//! change anything: scenarios act through real input.

use std::rc::Rc;

use fern_core::Store;
use fern_i18n::Locale;
use gpui::{App, AsyncApp, Bounds, Entity, Pixels};
use js_sys::{Object, Reflect, Uint8Array};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

use crate::storage::Progress;
use crate::sync::{Sync, SyncState};

/// A database set by the scenario before the page loads, in place of an empty one.
pub fn seed() -> Option<Vec<u8>> {
    let seed = Reflect::get(&js_sys::global(), &"__fernTestSeed".into()).ok()?;
    seed.dyn_into::<Uint8Array>().ok().map(|bytes| bytes.to_vec())
}

pub fn install(store: Rc<Store>, sync: Entity<Sync>, app: AsyncApp, locale: Locale) {
    let hooks = Object::new();
    expose(&hooks, "elements", || Ok(elements()));
    expose(&hooks, "locale", move || Ok(json!(locale.code())));
    expose(&hooks, "snapshot", move || snapshot(&store));
    expose(&hooks, "status", move || app.update(|cx| Ok(status(sync.read(cx), cx))));
    set(&js_sys::global(), "__fernTest", &hooks);
}

fn status(sync: &Sync, cx: &App) -> Value {
    let name = match sync.state() {
        SyncState::Off => "off",
        SyncState::Running => "running",
        SyncState::Done(_) => "done",
        SyncState::Failed(_) => "failed",
    };
    let problem = sync.problem().map(|problem| format!("{problem:?}"));
    let saved = cx.global::<Progress>().is_saved();
    json!({ "sync": name, "problem": problem, "saved": saved, "unsent": sync.has_unsent_changes() })
}

fn elements() -> Value {
    ui::painted::visible_elements()
        .into_iter()
        .map(|element| {
            json!({
                "id": element.id,
                "bounds": rectangle(element.bounds),
                "visible": rectangle(element.visible),
            })
        })
        .collect()
}

fn rectangle(bounds: Bounds<Pixels>) -> Value {
    json!({
        "x": f32::from(bounds.origin.x),
        "y": f32::from(bounds.origin.y),
        "width": f32::from(bounds.size.width),
        "height": f32::from(bounds.size.height),
    })
}

fn snapshot(store: &Store) -> anyhow::Result<Value> {
    let tasks: Vec<_> = store
        .tasks()?
        .into_iter()
        .map(|task| {
            json!({
                "id": task.id,
                "title": task.title,
                "notes": task.notes,
                "listId": task.list_id,
                "parentId": task.parent_id,
                "sectionId": task.section_id,
                "priority": task.priority,
                "tags": task.tags,
                "dueDate": task.due_date.map(|date| date.to_string()),
                "horizon": task.horizon.map(|horizon| horizon.as_code()),
                "dueTime": task.due_time.map(|time| time.to_string()),
                "completed": task.completed_at.is_some(),
                "deleted": task.deleted_at.is_some(),
            })
        })
        .collect();
    let lists: Vec<_> =
        store.lists()?.into_iter().map(|list| json!({ "id": list.id, "name": list.name })).collect();
    let focus_sessions: Vec<_> = store
        .focus_sessions()?
        .into_iter()
        .map(|session| {
            json!({
                "id": session.id,
                "title": session.title,
                "taskId": session.task_id,
                "startedAt": session.started_at,
                "endedAt": session.ended_at,
                "stopwatch": session.stopwatch,
            })
        })
        .collect();
    let focus_timers: Vec<_> = store
        .focus_timers(false)?
        .into_iter()
        .map(|timer| json!({ "id": timer.id, "name": timer.name, "minutes": timer.minutes }))
        .collect();
    let mut habits = Vec::new();
    for habit in store.habits()? {
        let checkins: Vec<_> = store
            .checkin_records(habit.id)?
            .into_iter()
            .map(|record| {
                json!({
                    "date": record.date.to_string(),
                    "amount": record.value,
                    "done": record.is_done(),
                    "note": record.note,
                    "mood": record.mood,
                })
            })
            .collect();
        habits.push(json!({
            "id": habit.id,
            "name": habit.name,
            "goal": habit.goal.map(|goal| json!({ "amount": goal.amount, "unit": goal.unit })),
            "reminders": habit.reminders.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "archived": habit.archived,
            "checkins": checkins,
        }));
    }
    let countdowns: Vec<_> = store
        .countdowns()?
        .into_iter()
        .map(|countdown| {
            json!({
                "id": countdown.id,
                "name": countdown.name,
                "kind": countdown.kind.as_str(),
                "date": countdown.date.to_string(),
                "archived": countdown.archived,
            })
        })
        .collect();
    Ok(json!({
        "tasks": tasks,
        "lists": lists,
        "focusSessions": focus_sessions,
        "focusTimers": focus_timers,
        "habits": habits,
        "countdowns": countdowns,
        "birthDate": store.setting("life_clock_birth_date")?,
    }))
}

fn expose(hooks: &Object, name: &str, read: impl Fn() -> anyhow::Result<Value> + 'static) {
    let function = Closure::<dyn Fn() -> Result<JsValue, JsValue>>::new(move || {
        let value = read().map_err(|err| JsError::new(&format!("{err:#}")))?;
        js_sys::JSON::parse(&value.to_string())
    });
    set(hooks, name, &function.into_js_value());
}

fn set(target: &JsValue, name: &str, value: &JsValue) {
    if Reflect::set(target, &name.into(), value).is_err() {
        desktop_common::logging::log_error("test_hooks", format!("cannot set {name}"));
    }
}
