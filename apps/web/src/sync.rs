//! Keeps the store in sync with the server the page comes from.

use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Local};
use desktop_common::data_version::data_changed;
use desktop_common::diagnostics::{log_event, redact_sensitive};
use desktop_common::logging::ResultExt as _;
use desktop_common::sync_types::{is_e2ee_error, is_incompatible_protocol};
use desktop_sync::browser::BrowserTransport;
use desktop_sync::exchange::{SyncPeer, SyncTransport, check_connection, run_sync_exchange_async};
use desktop_sync::transport_error::{SyncTransportError, sync_transport_error};
use fern_core::Store;
use fern_core::e2ee::{E2eeError, E2eeKey};
use fern_core::sync::SyncConfig;
use fern_i18n::Strings;
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{AsyncApp, Context, Task};
use serde_json::Value;

use crate::page;
use crate::storage::Progress;

/// The transport always asks the page's own origin. The store only needs to know that sync is on.
const THIS_ORIGIN: &str = "/";
/// Long enough to send a burst of typing at once.
const SEND_AFTER: Duration = Duration::from_secs(1);
const RECEIVE_EVERY: Duration = Duration::from_secs(60);
/// Lets the page draw what it is doing before deriving a key, which keeps it busy for a moment.
const DRAW_FIRST: Duration = Duration::from_millis(50);

#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    Offline,
    TokenRefused,
    LoginExpired,
    PassphraseRequired,
    PassphraseWrong,
    PassphraseUnused,
    IncompatibleProtocol { client: u32, server: u32 },
    Other(String),
}

impl Problem {
    fn of(error: &anyhow::Error) -> Self {
        if let Some(mismatch) = is_incompatible_protocol(error) {
            return Self::IncompatibleProtocol { client: mismatch.client, server: mismatch.server };
        }
        match (sync_transport_error(error), is_e2ee_error(error)) {
            (Some(SyncTransportError::Offline(_)), _) => Self::Offline,
            (Some(SyncTransportError::Unauthorized), _) => Self::TokenRefused,
            (Some(SyncTransportError::LoginExpired), _) => Self::LoginExpired,
            (_, Some(E2eeError::PassphraseRequired)) => Self::PassphraseRequired,
            (_, Some(E2eeError::WrongPassphrase)) => Self::PassphraseWrong,
            (_, Some(E2eeError::Malformed(_))) => Self::PassphraseUnused,
            _ => Self::Other(redact_sensitive(&format!("{error:#}"))),
        }
    }

    pub fn message(&self, strings: &Strings) -> String {
        match self {
            Self::Offline => strings.web_offline.into(),
            Self::TokenRefused => strings.web_token_refused.into(),
            Self::LoginExpired => strings.web_login_expired.into(),
            Self::PassphraseRequired => strings.web_passphrase_required.into(),
            Self::PassphraseWrong => strings.web_passphrase_wrong.into(),
            Self::PassphraseUnused => strings.web_passphrase_unused.into(),
            Self::IncompatibleProtocol { client, server } => strings
                .sync_incompatible_protocol
                .replace("{client}", &client.to_string())
                .replace("{server}", &server.to_string()),
            Self::Other(error) => strings.sync_failed.replace("{error}", error),
        }
    }

    /// Whether the connection form can fix it.
    pub fn is_about_credentials(&self) -> bool {
        matches!(
            self,
            Self::TokenRefused | Self::PassphraseRequired | Self::PassphraseWrong | Self::PassphraseUnused
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SyncState {
    Off,
    Running,
    Done(DateTime<Local>),
    Failed(Problem),
}

pub struct Sync {
    store: Rc<Store>,
    state: SyncState,
    /// What the last sync that finished failed with. Trying again doesn't clear it, only success does.
    problem: Option<Problem>,
    /// Something changed while a sync was running, so another follows it.
    again: bool,
    exchange: Option<Task<()>>,
    send_soon: Option<Task<()>>,
}

impl Sync {
    pub fn new(store: Rc<Store>, mut commits: UnboundedReceiver<()>, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            while commits.next().await.is_some() {
                while commits.try_recv().is_ok() {}
                if this.update(cx, |this, cx| this.send_soon(cx)).is_err() {
                    return;
                }
            }
        })
        .detach();

        let (wake, mut wakes) = unbounded();
        page::on_wake(move || {
            wake.unbounded_send(()).ok();
        });
        cx.spawn(async move |this, cx| {
            while wakes.next().await.is_some() {
                // Coming back raises several of these events at once.
                while wakes.try_recv().is_ok() {}
                if this.update(cx, |this, cx| this.sync_now(cx)).is_err() {
                    return;
                }
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(RECEIVE_EVERY).await;
                if this.update(cx, |this, cx| this.receive(cx)).is_err() {
                    return;
                }
            }
        })
        .detach();

        let mut this = Self { store, state: SyncState::Off, problem: None, again: false, exchange: None, send_soon: None };
        this.sync_now(cx);
        this
    }

    pub fn state(&self) -> &SyncState {
        &self.state
    }

    pub fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    /// The saved settings, or none while sync is off.
    pub fn config(&self) -> Option<SyncConfig> {
        self.store.sync_config().log_err("sync").flatten()
    }

    pub fn has_unsent_changes(&self) -> bool {
        self.config().is_some() && self.store.has_unsent_changes().log_err("sync").unwrap_or(false)
    }

    fn send_soon(&mut self, cx: &mut Context<Self>) {
        self.send_soon = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEND_AFTER).await;
            this.update(cx, |this, cx| {
                if this.has_unsent_changes() {
                    this.sync_now(cx);
                }
            })
            .ok();
        }));
    }

    /// Skips its turn while a sync runs. Following one that takes until its timeout with another
    /// would never leave time to say that the server doesn't answer.
    fn receive(&mut self, cx: &mut Context<Self>) {
        if self.exchange.is_none() {
            self.sync_now(cx);
        }
    }

    pub fn sync_now(&mut self, cx: &mut Context<Self>) {
        if self.exchange.is_some() {
            self.again = true;
            return;
        }
        let Some(config) = self.config() else {
            self.set_state(SyncState::Off, cx);
            return;
        };
        self.again = false;
        self.set_state(SyncState::Running, cx);
        let store = self.store.clone();
        self.exchange = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DRAW_FIRST).await;
            let result = exchange(&store, &config, cx).await;
            this.update(cx, |this, cx| this.finish(result, cx)).ok();
        }));
    }

    fn finish(&mut self, result: Result<Option<fern_core::sync::SyncOutcome>>, cx: &mut Context<Self>) {
        self.exchange = None;
        let again = std::mem::take(&mut self.again);
        match result {
            Ok(Some(outcome)) => {
                if outcome.applied > 0 {
                    data_changed(cx.entity_id(), cx);
                }
                self.set_state(SyncState::Done(Local::now()), cx);
                if again || self.has_unsent_changes() {
                    self.sync_now(cx);
                }
            }
            // The settings changed meanwhile.
            Ok(None) => self.sync_now(cx),
            Err(error) => {
                log_event("sync", redact_sensitive(&format!("sync failed: {error:#}")));
                // A failed exchange can already have kept a note that lost a conflict.
                data_changed(cx.entity_id(), cx);
                self.set_state(SyncState::Failed(Problem::of(&error)), cx);
                if again {
                    self.sync_now(cx);
                }
            }
        }
    }

    /// Saves the settings only once the server has accepted them.
    pub fn connect(&mut self, token: String, passphrase: String, cx: &mut Context<Self>) -> Task<Result<(), Problem>> {
        let config = SyncConfig { server: THIS_ORIGIN.into(), token, passphrase, ..Default::default() };
        let store = self.store.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DRAW_FIRST).await;
            let accepted = async {
                let key = key_of(&config)?;
                check_connection(&store, key.as_ref(), &mut BrowserTransport::new(&config.token)).await?;
                store.set_sync_config(&config)
            };
            accepted.await.map_err(|error| Problem::of(&error))?;
            this.update(cx, |this, cx| this.sync_now(cx)).ok();
            Ok(())
        })
    }

    /// Leaves for the login page. That reloads the app, so what isn't saved yet has to be first.
    pub fn sign_in(&self, cx: &mut Context<Self>) {
        let progress = cx.global::<Progress>().clone();
        cx.spawn(async move |_, cx| {
            progress.saved(cx).await;
            page::sign_in();
        })
        .detach();
    }

    fn set_state(&mut self, state: SyncState, cx: &mut Context<Self>) {
        match &state {
            SyncState::Failed(problem) => self.problem = Some(problem.clone()),
            SyncState::Off | SyncState::Done(_) => self.problem = None,
            SyncState::Running => {}
        }
        if self.state != state {
            self.state = state;
            cx.notify();
        }
    }
}

fn key_of(config: &SyncConfig) -> Result<Option<E2eeKey>> {
    if config.passphrase.is_empty() {
        return Ok(None);
    }
    Ok(Some(E2eeKey::from_passphrase(&config.passphrase)?))
}

/// Sends only what is saved in the browser. The server never returns a device's own edits, so one that
/// it has and this browser lost could be overwritten by a later edit of the same task.
struct SendSaved<'a> {
    transport: BrowserTransport,
    progress: Progress,
    cx: &'a AsyncApp,
}

impl SyncTransport for SendSaved<'_> {
    async fn post(&mut self, body: &Value) -> Result<Value> {
        self.progress.saved(self.cx).await;
        self.transport.post(body).await
    }

    fn answer_too_large(error: &anyhow::Error) -> bool {
        BrowserTransport::answer_too_large(error)
    }
}

async fn exchange(store: &Store, config: &SyncConfig, cx: &AsyncApp) -> Result<Option<fern_core::sync::SyncOutcome>> {
    let key = key_of(config)?;
    let progress = cx.update(|cx| cx.global::<Progress>().clone());
    let mut transport = SendSaved { transport: BrowserTransport::new(&config.token), progress, cx };
    let unchanged = |store: &Store| store.sync_config().ok().flatten().as_ref() == Some(config);
    run_sync_exchange_async(store, SyncPeer::SelfHosted, key.as_ref(), &mut transport, unchanged).await
}
