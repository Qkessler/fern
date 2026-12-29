//! Protocol v3 exchange over any [`SyncTransport`]. The caller owns authentication, cancellation
//! and scheduling. A batch's incoming pages share one deferred-FK transaction.

use std::future::Future;

use anyhow::{Result, ensure};
use fern_core::Store;
use fern_core::e2ee::{E2eeError, E2eeKey, is_encrypted_row};
use fern_core::sync::{DEFAULT_SYNC_BATCH_BYTES, SyncOutcome, parse_sync_answer_changes};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SyncPeer {
    /// Cloud chooses page sizes. Keep the existing authenticated request shape.
    Cloud,
    /// fern-server supports the optional v3 `limit` on pushes and pulls.
    SelfHosted,
}

// Older v3 servers count rows only. Shrink the pull further when the actual
// encoded response exceeds the HTTP transport's limit.
const PAGE_ROWS: usize = 32;
const MAX_BUFFERED_BYTES: usize = 512 * 1024 * 1024;
const MAX_PULL_PAGES: usize = 4096;
const MAX_PUSH_BATCHES: usize = 1024;

/// Carries one Protocol v3 request to the sync server and returns its JSON answer.
pub trait SyncTransport {
    fn post(&mut self, body: &Value) -> impl Future<Output = Result<Value>>;

    /// Whether `error`, returned by [`post`](Self::post), means the answer exceeded the transport's
    /// size limit. A read-only pull is then retried with fewer rows.
    fn answer_too_large(error: &anyhow::Error) -> bool;
}

/// Blocking form of [`run_sync_exchange_async`] for background threads.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_sync_exchange(
    store: &Store,
    peer: SyncPeer,
    key: Option<&E2eeKey>,
    post: impl FnMut(&Value) -> Result<Value>,
    still_valid: impl Fn(&Store) -> bool,
) -> Result<Option<SyncOutcome>> {
    use futures::FutureExt as _;

    run_sync_exchange_async(store, peer, key, &mut BlockingTransport(post), still_valid)
        .now_or_never()
        .ok_or_else(|| anyhow::anyhow!("a blocking sync transport left its request pending"))?
}

#[cfg(not(target_arch = "wasm32"))]
struct BlockingTransport<Post>(Post);

#[cfg(not(target_arch = "wasm32"))]
impl<Post: FnMut(&Value) -> Result<Value>> SyncTransport for BlockingTransport<Post> {
    fn post(&mut self, body: &Value) -> impl Future<Output = Result<Value>> {
        std::future::ready((self.0)(body))
    }

    fn answer_too_large(error: &anyhow::Error) -> bool {
        matches!(error.downcast_ref::<ureq::Error>(), Some(ureq::Error::BodyExceedsLimit(_)))
    }
}

/// `None` means the account or configuration changed while the exchange was
/// in flight. Any incomplete pull must leave both stored cursors untouched.
///
/// The store is only used between requests, never during one, so its owner can keep editing it while
/// a request is pending. [`Store::has_unsent_changes`] then stays true until another exchange sends
/// those edits. Dropping the future cancels the exchange the way a failed request does.
pub async fn run_sync_exchange_async<Transport: SyncTransport>(
    store: &Store,
    peer: SyncPeer,
    key: Option<&E2eeKey>,
    transport: &mut Transport,
    still_valid: impl Fn(&Store) -> bool,
) -> Result<Option<SyncOutcome>> {
    let mut total = SyncOutcome::default();
    let mut rows = PAGE_ROWS;
    for _ in 0..MAX_PUSH_BATCHES {
        if !still_valid(store) {
            return Ok(None);
        }
        let (request, more_outbound) = store.sync_request_batched_with_key(key, DEFAULT_SYNC_BATCH_BYTES)?;
        let sent = request.sent();
        let mut body = request.body;
        let mut position = body["since"].as_i64().unwrap_or_default();
        let mut changes = Vec::new();
        let mut superseded = Vec::new();
        let mut buffered = 0usize;
        let mut pages = 0;
        loop {
            let pushing = body["changes"].as_array().is_some_and(|c| !c.is_empty());
            if peer == SyncPeer::SelfHosted {
                // A push can carry one-off `superseded` rows. Never replay it to
                // negotiate size with an older server that has already committed.
                body["limit"] = Value::from(if pushing { 1 } else { rows });
            }
            if !still_valid(store) {
                return Ok(None);
            }
            let answer = match transport.post(&body).await {
                Err(err)
                    if peer == SyncPeer::SelfHosted
                        && !pushing
                        && rows > 1
                        && Transport::answer_too_large(&err) =>
                {
                    rows /= 2;
                    continue;
                }
                result => result?,
            };
            if !still_valid(store) {
                return Ok(None);
            }
            let (page, conflicts, next, more) = parse_sync_answer_changes(&answer)?;
            drop(answer);
            // A retry can fetch any missing page, but the server no longer has
            // the note replaced by this push. Save that copy before the next
            // network operation. Incoming rows still commit together at the end.
            if more && pushing && !conflicts.is_empty() {
                total.conflicts_preserved += store.preserve_push_conflicts(&conflicts, key)?;
            } else {
                buffered += conflicts.iter().map(|c| c.buffered_bytes()).sum::<usize>();
                superseded.extend(conflicts);
            }
            // An empty final page may repeat its cursor. A newly reset server
            // may also have an earlier final position on the initial request.
            ensure!(
                next >= 0 && (pages == 0 || next >= position) && (!more || next > position),
                "sync server returned an invalid page position ({position} -> {next})"
            );
            buffered += page.iter().map(|c| c.buffered_bytes()).sum::<usize>();
            ensure!(
                buffered <= MAX_BUFFERED_BYTES,
                "sync pull exceeds the in-memory batch limit"
            );
            changes.extend(page);
            position = next;
            pages += 1;
            if !more {
                break;
            }
            ensure!(
                pages < MAX_PULL_PAGES,
                "sync pull still has more pages after {pages} requests"
            );
            body = store.sync_pull_request(Some(position), None)?.body;
        }
        if !still_valid(store) {
            return Ok(None);
        }
        let outcome = store.finish_paginated_sync_with_key(sent, position, &changes, &superseded, key)?;
        total.applied += outcome.applied;
        total.conflicts_preserved += outcome.conflicts_preserved;
        if !more_outbound {
            return Ok(Some(total));
        }
    }
    anyhow::bail!("sync still has outgoing changes after {MAX_PUSH_BATCHES} batches")
}

/// Whether the server accepts the token, and `key` opens what is stored there. Sends no changes.
///
/// An exchange sends before it receives, so with a mistyped passphrase it would leave rows on the
/// server that no other device can read. Ask this before saving a new passphrase.
pub async fn check_connection<Transport: SyncTransport>(
    store: &Store,
    key: Option<&E2eeKey>,
    transport: &mut Transport,
) -> Result<()> {
    let mut since = 0;
    let mut rows = PAGE_ROWS;
    for _ in 0..MAX_PULL_PAGES {
        let request = store.sync_pull_request(Some(since), Some(rows))?;
        let answer = match transport.post(&request.body).await {
            Err(error) if rows > 1 && Transport::answer_too_large(&error) => {
                rows /= 2;
                continue;
            }
            result => result?,
        };
        let (changes, _, next, more) = parse_sync_answer_changes(&answer)?;
        // Deletions carry no row, so they say nothing about the key.
        if let Some((change, row)) = changes.iter().find_map(|change| Some((change, change.row.as_ref()?))) {
            match (key, is_encrypted_row(row)) {
                (Some(key), true) => drop(key.decrypt_row(&change.entity, &change.key, row)?),
                (None, true) => return Err(E2eeError::PassphraseRequired.into()),
                (Some(_), false) => {
                    return Err(E2eeError::Malformed("the server's data is not encrypted".into()).into());
                }
                (None, false) => {}
            }
            return Ok(());
        }
        if !more {
            return Ok(());
        }
        ensure!(next > since, "sync server returned an invalid page position ({since} -> {next})");
        since = next;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fern_core::sync::SyncConfig;
    use fern_server::Server;
    use futures::StreamExt as _;
    use futures::channel::{mpsc, oneshot};
    use futures::executor::block_on;
    use serde_json::json;

    #[test]
    fn a_connection_check_judges_the_passphrase_and_sends_nothing() -> Result<()> {
        let right = E2eeKey::from_raw_bytes([7; 32]);
        let wrong = E2eeKey::from_raw_bytes([8; 32]);
        let check = |server: &mut Server, key: Option<&E2eeKey>| {
            let store = Store::open_in_memory()?;
            store.add_task("Local only")?;
            let mut transport = BlockingTransport(|body: &Value| {
                assert_eq!(body["changes"], json!([]));
                server.sync(body)
            });
            let answer = block_on(check_connection(&store, key, &mut transport));
            assert!(store.has_unsent_changes()?);
            answer
        };
        let e2ee = |answer: Result<()>| answer.unwrap_err().downcast::<E2eeError>().unwrap();

        let mut empty = Server::open_in_memory()?;
        check(&mut empty, None)?;
        check(&mut empty, Some(&right))?;

        // A page of deletions comes first, so the check has to look further.
        let source = Store::open_in_memory()?;
        for index in 0..PAGE_ROWS + 1 {
            let task = source.add_task(&format!("Gone {index}"))?;
            source.purge_task(task.id)?;
        }
        source.add_task("Kept")?;
        let mut encrypted = Server::open_in_memory()?;
        encrypted.sync(&source.sync_request_with_key(Some(&right))?.body)?;
        check(&mut encrypted, Some(&right))?;
        assert_eq!(e2ee(check(&mut encrypted, Some(&wrong))), E2eeError::WrongPassphrase);
        assert_eq!(e2ee(check(&mut encrypted, None)), E2eeError::PassphraseRequired);

        let mut plain = Server::open_in_memory()?;
        plain.sync(&source.sync_request()?.body)?;
        check(&mut plain, None)?;
        assert!(matches!(e2ee(check(&mut plain, Some(&right))), E2eeError::Malformed(_)));
        Ok(())
    }

    #[test]
    fn encrypted_pull_over_http_keeps_dependencies_across_pages() -> Result<()> {
        let key = E2eeKey::from_raw_bytes([7; 32]);
        let source = Store::open_in_memory()?;
        let child = source.add_task("child")?;
        let parent = source.add_task("parent")?;
        source.set_parent(child.id, Some(parent.id))?;
        for i in 0..63 {
            source.add_task(&format!("Note {i}"))?;
        }
        // Force the parent to be sent after the child, across a page boundary.
        source.set_notes(parent.id, "parent notes")?;
        let mut server = Server::open_in_memory()?;
        let legacy = source.sync_request_with_key(Some(&key))?;
        assert!(legacy.body.get("limit").is_none());
        server.sync(&legacy.body)?;

        let http = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = http.server_addr().to_ip().unwrap().port();
        let token = "local-exchange-test-only";
        std::thread::spawn(move || fern_server::serve(&http, server, token));
        let config = SyncConfig {
            server: format!("http://127.0.0.1:{port}"),
            token: token.to_owned(),
            ..Default::default()
        };
        let other = Store::open_in_memory()?;
        let mut pages = 0;
        let result = run_sync_exchange(
            &other,
            SyncPeer::SelfHosted,
            Some(&key),
            |body| {
                assert_eq!(body["limit"], PAGE_ROWS);
                assert!(body["changes"].as_array().unwrap().is_empty());
                pages += 1;
                crate::sync::post(&config, body)
            },
            |_| true,
        )?
        .unwrap();
        assert_eq!(pages, 3);
        assert_eq!(result.applied, 65);
        assert_eq!(other.task(child.id)?.unwrap().parent_id, Some(parent.id));
        assert_eq!(other.task(parent.id)?.unwrap().notes, "parent notes");
        assert!(!other.has_unsent_changes()?);
        Ok(())
    }

    #[test]
    fn interrupted_pull_restarts_at_last_commit_and_finishes_after_64_pages() -> Result<()> {
        let source = Store::open_in_memory()?;
        for i in 0..65 {
            source.add_task(&format!("Note {i}"))?;
        }
        let mut server = Server::open_in_memory()?;
        server.sync(&source.sync_request()?.body)?;
        let other = Store::open_in_memory()?;
        let local = other.add_task("Unacknowledged")?;
        for interrupt in [true, false] {
            let mut pages = 0;
            let result = run_sync_exchange(
                &other,
                SyncPeer::SelfHosted,
                None,
                |body| {
                    assert!(body["limit"].as_u64().unwrap() > 0);
                    assert_eq!(body["since"], pages);
                    if pages == 0 {
                        assert_eq!(body["changes"][0]["key"], local.id.to_string());
                    } else {
                        assert_eq!(body["changes"], json!([]));
                    }
                    if interrupt && pages == 2 {
                        anyhow::bail!("connection closed");
                    }
                    pages += 1;
                    let mut request = body.clone();
                    request["limit"] = json!(1);
                    server.sync(&request)
                },
                |_| true,
            );
            if interrupt {
                assert!(result.is_err());
                assert_eq!(other.tasks()?.len(), 1);
                assert_eq!(other.sync_seen_position()?, 0);
                assert!(other.has_unsent_changes()?);
            } else {
                assert_eq!(result?.unwrap().applied, 65);
                assert_eq!(pages, 65);
                assert_eq!(other.tasks()?.len(), 66);
                assert!(!other.has_unsent_changes()?);
            }
        }
        Ok(())
    }

    #[test]
    fn cloud_edits_survive_failed_auth_restart_and_same_account_sign_in() -> Result<()> {
        use desktop_common::sync::CloudApiError;
        use fern_core::cloud::CloudMeta;

        let meta = CloudMeta {
            server_url: "https://cloud.example.org".into(),
            user_id: "original-user".into(),
            email: "local@example.org".into(),
            ..Default::default()
        };
        let key = E2eeKey::from_raw_bytes([42; 32]);
        let mut server = Server::open_in_memory()?;
        let dir = std::env::temp_dir().join(format!("fern-reauth-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir(&dir)?;
        let path = dir.join("tasks.db");
        let local = Store::open(&path)?;
        local.set_cloud_meta(Some(&meta))?;
        let id = local.add_task("Already synced")?.id;
        run_sync_exchange(&local, SyncPeer::Cloud, Some(&key), |b| server.sync(b), |_| true)?;
        let seen = local.sync_seen_position()?;
        assert!(seen > 0);
        assert!(!local.has_unsent_changes()?);

        local.set_notes(id, "Offline edit")?;
        let new_id = local.add_task("Offline task")?.id;
        let failed = run_sync_exchange(
            &local, SyncPeer::Cloud, Some(&key),
            |_| Err(CloudApiError::NotSignedIn.into()), |_| true,
        );
        assert!(failed.is_err());
        assert!(local.has_unsent_changes()?);
        drop(local);

        let reopened = Store::open(&path)?;
        reopened.set_cloud_meta(Some(&meta))?;
        assert_eq!(reopened.sync_seen_position()?, seen);
        assert!(reopened.has_unsent_changes()?);
        run_sync_exchange(&reopened, SyncPeer::Cloud, Some(&key), |body| {
            assert_eq!(body["since"], seen);
            assert!(reopened.has_unsent_changes()?);
            assert!(!body.to_string().contains("Offline"));
            server.sync(body)
        }, |_| true)?;
        assert!(!reopened.has_unsent_changes()?);
        drop(reopened);
        std::fs::remove_dir_all(dir)?;

        let second = Store::open_in_memory()?;
        run_sync_exchange(&second, SyncPeer::Cloud, Some(&key), |b| server.sync(b), |_| true)?;
        assert_eq!(second.tasks()?.len(), 2);
        assert_eq!(second.task(id)?.unwrap().notes, "Offline edit");
        assert_eq!(second.task(new_id)?.unwrap().title, "Offline task");
        Ok(())
    }

    #[test]
    fn cloud_preserves_an_encrypted_overwritten_note_if_the_next_page_fails() -> Result<()> {
        let key = E2eeKey::from_raw_bytes([17; 32]);
        let local = Store::open_in_memory()?;
        let task = local.add_task("Shared")?;
        local.set_notes(task.id, "Remote draft")?;
        let mut remote = local.sync_request_with_key(Some(&key))?.body;
        remote["device"] = json!("another-device");
        remote["changes"][0]["at"] = json!(1);
        let mut server = Server::open_in_memory()?;
        server.sync(&remote)?;
        let source = Store::open_in_memory()?;
        source.add_task("First page")?;
        source.add_task("Second page")?;
        server.sync(&source.sync_request_with_key(Some(&key))?.body)?;
        local.set_notes(task.id, "Local draft")?;

        for interrupt in [true, false] {
            let mut calls = 0;
            let result = run_sync_exchange(
                &local,
                SyncPeer::Cloud,
                Some(&key),
                |body| {
                    // Keep the payload accepted by existing Cloud endpoints.
                    assert_eq!(body.as_object().unwrap().len(), 4);
                    for field in ["device", "protocol", "changes", "since"] {
                        assert!(body.get(field).is_some());
                    }
                    assert_eq!(body["protocol"], 3);
                    calls += 1;
                    if calls == 2 && interrupt {
                        anyhow::bail!("second page unavailable");
                    }
                    let mut request = body.clone();
                    request["limit"] = json!(1); // The API chooses its own page size.
                    server.sync(&request)
                },
                |_| true,
            );
            assert_eq!(calls, 2);
            if interrupt {
                assert!(result.is_err());
                assert!(local.has_unsent_changes()?);
                assert_eq!(local.sync_seen_position()?, 0);
                assert_eq!(local.tasks()?.len(), 1);
            } else {
                assert_eq!(result?.unwrap().applied, 2);
                assert!(!local.has_unsent_changes()?);
                assert_eq!(local.tasks()?.len(), 3);
            }
            let notes = local.task(task.id)?.unwrap().notes;
            assert!(notes.starts_with("Local draft"));
            assert_eq!(notes.matches("Remote draft").count(), 1);
        }
        Ok(())
    }

    #[test]
    fn invalid_cursor_or_account_switch_does_not_acknowledge_changes() -> Result<()> {
        let store = Store::open_in_memory()?;
        store.add_task("Pending")?;
        let valid = std::cell::Cell::new(true);
        for cancel in [false, true] {
            let result = run_sync_exchange(
                &store,
                SyncPeer::Cloud,
                None,
                |body| {
                    assert!(body.get("limit").is_none());
                    valid.set(!cancel);
                    Ok(json!({"position": 0, "changes": [], "has_more": true}))
                },
                |_| valid.get(),
            );
            if cancel {
                assert!(result?.is_none());
            } else {
                assert!(result.is_err());
            }
            assert!(store.has_unsent_changes()?);
            assert_eq!(store.sync_seen_position()?, 0);
        }
        Ok(())
    }

    #[test]
    fn an_older_copy_gets_its_own_later_edits_back_after_rejoining() -> Result<()> {
        let mut server = Server::open_in_memory()?;
        let mut sync = |store: &Store| {
            run_sync_exchange(store, SyncPeer::SelfHosted, None, |body| server.sync(body), |_| true)
        };
        let store = Store::open_in_memory()?;
        let task = store.add_task("Draft")?;
        store.set_notes(task.id, "First")?;
        sync(&store)?;
        let older = store.to_bytes()?;
        std::thread::sleep(std::time::Duration::from_millis(5));
        store.set_notes(task.id, "Second")?;
        store.add_task("Later")?;
        sync(&store)?;

        let recovered = Store::open_from_bytes(&older)?;
        sync(&recovered)?;
        assert_eq!(recovered.tasks()?.len(), 1, "the server keeps a device's own edits back");
        recovered.rejoin_sync()?;
        sync(&recovered)?;
        assert_eq!(recovered.tasks()?.len(), 2);
        assert_eq!(recovered.task(task.id)?.unwrap().notes, "Second", "no conflict is made up");
        assert!(!recovered.has_unsent_changes()?);
        Ok(())
    }

    #[test]
    fn a_connection_check_asks_for_fewer_rows_when_the_answer_is_too_large() -> Result<()> {
        let mut limits = Vec::new();
        let mut transport = BlockingTransport(|body: &Value| {
            limits.push(body["limit"].as_u64().unwrap());
            if limits.len() < 3 {
                return Err(ureq::Error::BodyExceedsLimit(1024).into());
            }
            Ok(json!({"position": 5, "changes": []}))
        });
        block_on(check_connection(&Store::open_in_memory()?, None, &mut transport))?;
        let first = PAGE_ROWS as u64;
        assert_eq!(limits, [first, first / 2, first / 4]);
        Ok(())
    }

    #[test]
    fn only_a_read_only_oversized_self_hosted_request_can_be_retried() -> Result<()> {
        let store = Store::open_in_memory()?;
        let mut limits = Vec::new();
        run_sync_exchange(
            &store,
            SyncPeer::SelfHosted,
            None,
            |body| {
                limits.push(body["limit"].as_u64().unwrap());
                if limits.len() == 1 {
                    return Err(ureq::Error::BodyExceedsLimit(1024).into());
                }
                Ok(json!({"position": 5, "changes": []}))
            },
            |_| true,
        )?;
        assert_eq!(limits, [PAGE_ROWS as u64, PAGE_ROWS as u64 / 2]);
        assert_eq!(store.sync_seen_position()?, 5);

        store.add_task("Pending")?;
        for peer in [SyncPeer::Cloud, SyncPeer::SelfHosted] {
            let mut calls = 0;
            let result = run_sync_exchange(
                &store,
                peer,
                None,
                |_| {
                    calls += 1;
                    Err(ureq::Error::BodyExceedsLimit(1024).into())
                },
                |_| true,
            );
            assert!(result.is_err());
            assert_eq!(calls, 1);
            assert!(store.has_unsent_changes()?);
        }
        Ok(())
    }

    struct ThreadedTransport {
        config: SyncConfig,
        answered: Option<mpsc::UnboundedSender<oneshot::Sender<()>>>,
    }

    impl ThreadedTransport {
        fn new(config: &SyncConfig) -> Self {
            Self { config: config.clone(), answered: None }
        }

        fn pausing(config: &SyncConfig) -> (Self, mpsc::UnboundedReceiver<oneshot::Sender<()>>) {
            let (answered, paused) = mpsc::unbounded();
            (Self { config: config.clone(), answered: Some(answered) }, paused)
        }
    }

    impl SyncTransport for ThreadedTransport {
        async fn post(&mut self, body: &Value) -> Result<Value> {
            let (config, body) = (self.config.clone(), body.clone());
            let (sender, answer) = oneshot::channel();
            std::thread::spawn(move || sender.send(crate::sync::post(&config, &body)).ok());
            let answer = answer.await?;
            if let Some(answered) = &self.answered {
                let (resume, resumed) = oneshot::channel();
                answered.unbounded_send(resume)?;
                resumed.await?;
            }
            answer
        }

        fn answer_too_large(_: &anyhow::Error) -> bool {
            false
        }
    }

    fn start_server() -> Result<SyncConfig> {
        let http = tiny_http::Server::http("127.0.0.1:0").map_err(anyhow::Error::msg)?;
        let config = SyncConfig {
            server: format!("http://{}", http.server_addr()),
            token: "async-exchange-test-only".into(),
            ..Default::default()
        };
        let token = config.token.clone();
        let server = Server::open_in_memory()?;
        std::thread::spawn(move || fern_server::serve(&http, server, &token));
        Ok(config)
    }

    async fn sync_over<Transport: SyncTransport>(
        store: &Store,
        key: Option<&E2eeKey>,
        transport: &mut Transport,
    ) -> Result<SyncOutcome> {
        let outcome = run_sync_exchange_async(store, SyncPeer::SelfHosted, key, transport, |_| true).await?;
        outcome.ok_or_else(|| anyhow::anyhow!("the exchange was cancelled"))
    }

    #[test]
    fn async_exchange_carries_edits_both_ways_through_a_real_server() -> Result<()> {
        for key in [None, Some(E2eeKey::from_raw_bytes([23; 32]))] {
            let config = start_server()?;
            let transport = &mut ThreadedTransport::new(&config);
            let (phone, laptop) = (Store::open_in_memory()?, Store::open_in_memory()?);
            for number in 0..70 {
                laptop.add_task(&format!("Task {number}"))?;
            }
            let shared = laptop.add_task("Renew the passport")?;
            block_on(async {
                sync_over(&laptop, key.as_ref(), transport).await?;
                assert_eq!(sync_over(&phone, key.as_ref(), transport).await?.applied, 71);
                phone.set_completed(shared.id, true)?;
                sync_over(&phone, key.as_ref(), transport).await?;
                assert_eq!(sync_over(&laptop, key.as_ref(), transport).await?.applied, 1);
                anyhow::Ok(())
            })?;
            assert!(laptop.task(shared.id)?.unwrap().completed_at.is_some());
            assert!(!phone.has_unsent_changes()?);
            assert!(!laptop.has_unsent_changes()?);
        }
        Ok(())
    }

    #[test]
    fn edits_made_while_a_request_is_pending_survive_and_are_sent_next_time() -> Result<()> {
        for key in [None, Some(E2eeKey::from_raw_bytes([29; 32]))] {
            let config = start_server()?;
            let (phone, laptop) = (Store::open_in_memory()?, Store::open_in_memory()?);
            laptop.add_task("From the laptop")?;
            block_on(sync_over(&laptop, key.as_ref(), &mut ThreadedTransport::new(&config)))?;

            let draft = phone.add_task("Draft")?;
            let (mut transport, mut paused) = ThreadedTransport::pausing(&config);
            let edit_mid_exchange = async {
                let resume = paused.next().await.expect("the exchange sent no request");
                phone.set_title(draft.id, "Edited while syncing")?;
                let added = phone.add_task("Added while syncing")?;
                resume.send(()).ok();
                anyhow::Ok(added)
            };
            let (outcome, added) =
                block_on(async { futures::join!(sync_over(&phone, key.as_ref(), &mut transport), edit_mid_exchange) });
            let added = added?;
            assert_eq!(outcome?.applied, 1);
            assert_eq!(phone.task(draft.id)?.unwrap().title, "Edited while syncing");
            assert_eq!(phone.tasks()?.len(), 3);
            assert!(phone.has_unsent_changes()?);

            let transport = &mut ThreadedTransport::new(&config);
            block_on(sync_over(&laptop, key.as_ref(), transport))?;
            assert_eq!(laptop.task(draft.id)?.unwrap().title, "Draft");
            assert!(laptop.task(added.id)?.is_none());

            block_on(sync_over(&phone, key.as_ref(), transport))?;
            assert!(!phone.has_unsent_changes()?);
            block_on(sync_over(&laptop, key.as_ref(), transport))?;
            assert_eq!(laptop.task(draft.id)?.unwrap().title, "Edited while syncing");
            assert_eq!(laptop.task(added.id)?.unwrap().title, "Added while syncing");
        }
        Ok(())
    }

    #[test]
    fn an_edit_to_a_task_in_the_pending_answer_wins_and_reaches_the_other_device() -> Result<()> {
        let config = start_server()?;
        let transport = &mut ThreadedTransport::new(&config);
        let (phone, laptop) = (Store::open_in_memory()?, Store::open_in_memory()?);
        let shared = laptop.add_task("Original")?;
        block_on(sync_over(&laptop, None, transport))?;
        block_on(sync_over(&phone, None, transport))?;
        laptop.set_title(shared.id, "From the laptop")?;
        laptop.set_notes(shared.id, "Laptop notes")?;
        block_on(sync_over(&laptop, None, transport))?;
        std::thread::sleep(std::time::Duration::from_millis(5));

        let (mut pausing, mut paused) = ThreadedTransport::pausing(&config);
        let edit_mid_exchange = async {
            let resume = paused.next().await.expect("the exchange sent no request");
            phone.set_title(shared.id, "From the phone")?;
            resume.send(()).ok();
            anyhow::Ok(())
        };
        let (outcome, edited) =
            block_on(async { futures::join!(sync_over(&phone, None, &mut pausing), edit_mid_exchange) });
        edited?;
        outcome?;
        assert_eq!(phone.task(shared.id)?.unwrap().title, "From the phone");
        assert!(phone.has_unsent_changes()?);

        block_on(sync_over(&phone, None, transport))?;
        block_on(sync_over(&laptop, None, transport))?;
        assert_eq!(laptop.task(shared.id)?.unwrap().title, "From the phone");
        Ok(())
    }

    #[test]
    fn dropping_a_pending_exchange_acknowledges_nothing() -> Result<()> {
        let config = start_server()?;
        let store = Store::open_in_memory()?;
        store.add_task("Pending")?;
        let (mut transport, mut paused) = ThreadedTransport::pausing(&config);
        block_on(async {
            let exchange = std::pin::pin!(sync_over(&store, None, &mut transport));
            let stopped = futures::future::select(exchange, paused.next()).await;
            assert!(matches!(stopped, futures::future::Either::Right(_)));
        });
        assert!(store.has_unsent_changes()?);
        assert_eq!(store.sync_seen_position()?, 0);
        block_on(sync_over(&store, None, &mut ThreadedTransport::new(&config)))?;
        assert!(!store.has_unsent_changes()?);
        Ok(())
    }
}
