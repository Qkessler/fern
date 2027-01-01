//! A second device for sync tests: one store on disk, driven from the command line. Prints JSON.
//!
//! ```text
//! export FERN_PEER_URL=http://127.0.0.1:8650 FERN_PEER_TOKEN=<token> FERN_PEER_PASSPHRASE=<optional>
//! cargo run -p desktop_sync --example sync_peer -- --data peer.db sync
//! cargo run -p desktop_sync --example sync_peer -- --data peer.db add "Buy milk"
//! cargo run -p desktop_sync --example sync_peer -- --data peer.db complete <task id>
//! cargo run -p desktop_sync --example sync_peer -- --data peer.db note <task id> "Two litres"
//! cargo run -p desktop_sync --example sync_peer -- --data peer.db priority <task id> high
//! cargo run -p desktop_sync --example sync_peer -- --data peer.db list
//! cargo run -p desktop_sync --example sync_peer -- --data peer.db focus "Read" 25
//! cargo run -p desktop_sync --example sync_peer -- --data peer.db sessions
//! cargo run -p desktop_sync --example sync_peer -- --data peer.db add-habit "Drink water"
//! cargo run -p desktop_sync --example sync_peer -- --data peer.db check-in <habit id>
//! cargo run -p desktop_sync --example sync_peer -- --data peer.db list-habits
//! cargo run -p desktop_sync --example sync_peer -- --data peer.db add-countdown "Lisbon" 2027-05-01
//! cargo run -p desktop_sync --example sync_peer -- --data peer.db countdowns
//! ```

use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, bail, ensure};
use chrono::Local;
use desktop_sync::exchange::{SyncPeer, run_sync_exchange};
use fern_core::focus::FocusSession;
use fern_core::habit::Habit;
use fern_core::sync::SyncConfig;
use fern_core::{Countdown, CountdownKind, Id, Priority, Store, Task};
use serde_json::{Value, json};

const USAGE: &str = "\
usage: sync_peer --data FILE COMMAND

commands:
  sync             exchange changes with the server
  add TITLE        add a task to the Inbox
  complete ID      complete a task
  note ID TEXT     replace a task's notes
  priority ID NAME set a task's priority: none, low, medium or high
  list             list every task
  focus TITLE MIN  record a focus session that ends now
  sessions         list every focus session
  add-habit NAME   add a daily habit
  check-in ID      check in a habit for today
  list-habits      list every habit with the days it was done on
  add-countdown NAME DATE
                   add a countdown to a day such as 2027-05-01
  countdowns       list every countdown

environment variables for sync:
  FERN_PEER_URL                   server address (required)
  FERN_PEER_TOKEN                 sync token (required)
  FERN_PEER_PASSPHRASE            encryption passphrase
  FERN_PEER_ACCESS_CLIENT_ID      Cloudflare Access service token
  FERN_PEER_ACCESS_CLIENT_SECRET";

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let ["--data", path, command @ ..] = arguments.as_slice() else {
        bail!("{USAGE}");
    };
    let store = Store::open(path).with_context(|| format!("can't open {path}"))?;
    let answer = match command {
        ["sync"] => sync(&store)?,
        ["add", title] => task_json(&store.add_task(title)?),
        ["complete", id] => edit(&store, id, |task_id| store.complete(task_id, true).map(drop))?,
        ["note", id, text] => edit(&store, id, |task_id| store.set_notes(task_id, text))?,
        ["priority", id, name] => {
            let priority: Priority = serde_json::from_value(json!(name)).context(USAGE)?;
            edit(&store, id, |task_id| store.set_priority(task_id, priority))?
        }
        ["list"] => store.tasks()?.iter().map(task_json).collect(),
        ["focus", title, minutes] => record_focus(&store, title, minutes)?,
        ["sessions"] => store.focus_sessions()?.iter().map(session_json).collect(),
        ["add-habit", name] => habit_json(&store, &store.add_habit(name)?)?,
        ["check-in", id] => check_in(&store, id)?,
        ["list-habits"] => {
            let habits = store.habits()?;
            habits.iter().map(|habit| habit_json(&store, habit)).collect::<Result<_>>()?
        }
        ["add-countdown", name, date] => {
            let date = date.parse().with_context(|| format!("{date} is not a date"))?;
            countdown_json(&store.add_countdown(name, date, CountdownKind::Countdown)?)
        }
        ["countdowns"] => store.countdowns()?.iter().map(countdown_json).collect(),
        _ => bail!("{USAGE}"),
    };
    println!("{answer}");
    Ok(())
}

fn sync(store: &Store) -> Result<Value> {
    let config = SyncConfig {
        server: variable("FERN_PEER_URL"),
        token: variable("FERN_PEER_TOKEN"),
        passphrase: variable("FERN_PEER_PASSPHRASE"),
        access_client_id: variable("FERN_PEER_ACCESS_CLIENT_ID"),
        access_client_secret: variable("FERN_PEER_ACCESS_CLIENT_SECRET"),
    };
    ensure!(config.is_configured(), "set FERN_PEER_URL and FERN_PEER_TOKEN");
    store.set_sync_config(&config)?;
    let key = store.sync_passphrase_key()?;
    let post = |body: &Value| desktop_sync::sync::post(&config, body);
    let outcome = run_sync_exchange(store, SyncPeer::SelfHosted, key.as_ref(), post, |_| true)?
        .context("the exchange was cancelled")?;
    Ok(json!({ "applied": outcome.applied, "conflicts_preserved": outcome.conflicts_preserved }))
}

fn edit(store: &Store, argument: &str, change: impl FnOnce(Id) -> Result<()>) -> Result<Value> {
    let task_id = argument.parse().with_context(|| format!("{argument} is not a task id"))?;
    ensure!(store.task(task_id)?.is_some(), "there is no task {task_id}");
    change(task_id)?;
    let task = store.task(task_id)?.context("the task is gone")?;
    Ok(task_json(&task))
}

fn record_focus(store: &Store, title: &str, minutes: &str) -> Result<Value> {
    let minutes: i64 = minutes.parse().with_context(|| format!("{minutes} is not a number of minutes"))?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as i64;
    let session = store.add_focus_session(None, title, now - minutes * 60_000, now)?;
    Ok(session_json(&session))
}

fn session_json(session: &FocusSession) -> Value {
    json!({
        "id": session.id.to_string(),
        "title": session.title,
        "startedAt": session.started_at,
        "endedAt": session.ended_at,
    })
}

fn countdown_json(countdown: &Countdown) -> Value {
    json!({
        "id": countdown.id.to_string(),
        "name": countdown.name,
        "date": countdown.date.to_string(),
        "archived": countdown.archived,
    })
}

fn task_json(task: &Task) -> Value {
    json!({
        "id": task.id.to_string(),
        "title": task.title,
        "notes": task.notes,
        "priority": task.priority,
        "completed": task.completed_at.is_some(),
        "deleted": task.deleted_at.is_some(),
    })
}

fn check_in(store: &Store, argument: &str) -> Result<Value> {
    let habit_id: Id = argument.parse().with_context(|| format!("{argument} is not a habit id"))?;
    let habits = store.habits()?;
    let habit = habits.iter().find(|habit| habit.id == habit_id).with_context(|| format!("there is no habit {habit_id}"))?;
    let today = Local::now().date_naive();
    if !store.checkins(habit_id)?.contains(&today) {
        store.toggle_checkin(habit_id, today)?;
    }
    habit_json(store, habit)
}

fn habit_json(store: &Store, habit: &Habit) -> Result<Value> {
    let mut done: Vec<String> = store.checkins(habit.id)?.iter().map(ToString::to_string).collect();
    done.sort();
    Ok(json!({ "id": habit.id.to_string(), "name": habit.name, "done": done }))
}

fn variable(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}
