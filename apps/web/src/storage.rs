//! Keeps the store in the browser. It lives in memory, and every committed write leads to a save of
//! the whole database through `page/storage.js`.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use desktop_common::logging::{log_error, log_warn};
use fern_core::Store;
use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedReceiver;
use gpui::{App, AsyncApp, Global};
use js_sys::{Array, Promise, Uint8Array};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

const RETRY_AFTER: Duration = Duration::from_secs(3);
const CHECK_SAVED_EVERY: Duration = Duration::from_millis(50);

// Not through `window`, for the reason given in `page.rs`.
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = __fernStorage, js_name = copies)]
    fn copies() -> Array;

    #[wasm_bindgen(js_namespace = __fernStorage, js_name = opened)]
    fn opened(index: u32);

    /// Whether a newer copy than those in `copies` was incomplete.
    #[wasm_bindgen(js_namespace = __fernStorage, js_name = isOlderCopy)]
    fn is_older_copy() -> bool;

    #[wasm_bindgen(js_namespace = __fernStorage, js_name = save)]
    fn save(bytes: Uint8Array) -> Promise;
}

/// How the last save went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveState {
    Saved,
    /// It failed for this reason. Another attempt follows.
    Failed(String),
}

impl Global for SaveState {}

/// Opens the newest saved copy, or an empty store on the first visit.
pub fn open() -> Result<Store> {
    let copies = copies();
    let mut damage = None;
    for index in 0..copies.length() {
        let bytes = Uint8Array::from(copies.get(index)).to_vec();
        match Store::open_from_bytes(&bytes) {
            Ok(store) => {
                if index > 0 || is_older_copy() {
                    store.rejoin_sync()?;
                }
                opened(index);
                return Ok(store);
            }
            // Any other error, such as data from a newer version, must not bring older data back.
            Err(error) if Store::is_corruption_error(&error) => {
                log_warn("storage", format!("saved copy {index} is damaged: {error:#}"));
                damage = Some(error);
            }
            Err(error) => return Err(error),
        }
    }
    if let Some(error) = damage {
        return Err(error);
    }
    #[cfg(feature = "test-hooks")]
    if let Some(database) = crate::test_hooks::seed() {
        return Store::open_from_bytes(&database);
    }
    Store::open_in_memory()
}

/// Counts the store's commits, and how many of them the last good save includes.
#[derive(Clone, Default)]
pub struct Progress(Arc<Counts>);

#[derive(Default)]
struct Counts {
    committed: AtomicU64,
    saved: AtomicU64,
}

impl Progress {
    pub fn note_commit(&self) {
        self.0.committed.fetch_add(1, Ordering::Relaxed);
    }

    pub fn is_saved(&self) -> bool {
        self.0.saved.load(Ordering::Relaxed) == self.0.committed.load(Ordering::Relaxed)
    }
}

impl Progress {
    /// Waits until everything committed so far is saved.
    pub async fn saved(&self, cx: &AsyncApp) {
        let committed = self.0.committed.load(Ordering::Relaxed);
        while self.0.saved.load(Ordering::Relaxed) < committed {
            cx.background_executor().timer(CHECK_SAVED_EVERY).await;
        }
    }
}

impl Global for Progress {}

/// Saves the store now and after each of `commits`. Saves never overlap, and edits made during one
/// are all in the next.
pub fn keep_saved(store: Rc<Store>, progress: Progress, mut commits: UnboundedReceiver<()>, cx: &mut App) {
    cx.set_global(progress.clone());
    cx.set_global(SaveState::Saved);
    cx.spawn(async move |cx| {
        loop {
            let included = progress.0.committed.load(Ordering::Relaxed);
            if let Err(error) = save_once(&store).await {
                log_error("storage", format!("cannot save: {error:#}"));
                cx.update(|cx| cx.set_global(SaveState::Failed(format!("{error:#}"))));
                cx.background_executor().timer(RETRY_AFTER).await;
                continue;
            }
            progress.0.saved.store(included, Ordering::Relaxed);
            cx.update(|cx| cx.set_global(SaveState::Saved));
            while progress.is_saved() {
                if commits.next().await.is_none() {
                    return;
                }
            }
        }
    })
    .detach();
}

async fn save_once(store: &Store) -> Result<()> {
    let database = store.to_bytes().context("cannot copy the database")?;
    JsFuture::from(save(Uint8Array::from(database.as_slice())))
        .await
        .map_err(|error| anyhow!("{}", String::from(js_sys::Object::from(error).to_string())))?;
    Ok(())
}
