//! Sync over the browser's `fetch`, for the web app served from the same origin as `fern-server`.

use desktop_common::diagnostics::{log_event, redact_sensitive};
use fern_core::sync::MAX_SYNC_RESPONSE_BYTES;
use serde_json::Value;
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortSignal, Headers, ReadableStreamDefaultReader, RequestCache, RequestCredentials, RequestInit, RequestMode,
    RequestRedirect, Response, ResponseType,
};

use crate::exchange::SyncTransport;
use crate::transport_error::{SyncTransportError, read_answer, sync_transport_error};

const SYNC_URL: &str = "/sync";
/// The whole request, including its body, must finish within this time, as on the desktop.
const REQUEST_TIMEOUT_MS: u32 = 45_000;
const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;

/// Sends the bearer token and the origin's cookies. It has no Access service token to send: in the
/// browser, Cloudflare Access recognises the user's own login cookie.
pub struct BrowserTransport {
    token: String,
}

impl BrowserTransport {
    pub fn new(token: &str) -> Self {
        Self { token: token.trim().to_owned() }
    }

    async fn fetch(&self, body: &Value) -> anyhow::Result<Value> {
        let headers = Headers::new().map_err(offline)?;
        headers.set("Content-Type", "application/json").map_err(offline)?;
        // A token that can't be written in a header can't be the server's token either.
        headers
            .set("Authorization", &format!("Bearer {}", self.token))
            .map_err(|_| SyncTransportError::Unauthorized)?;

        let init = RequestInit::new();
        init.set_method("POST");
        init.set_headers(&headers);
        init.set_body(&JsValue::from_str(&body.to_string()));
        init.set_mode(RequestMode::SameOrigin);
        init.set_credentials(RequestCredentials::SameOrigin);
        init.set_cache(RequestCache::NoStore);
        init.set_redirect(RequestRedirect::Manual);
        init.set_signal(Some(&AbortSignal::timeout_with_u32(REQUEST_TIMEOUT_MS)));

        let window = web_sys::window().ok_or_else(|| anyhow::anyhow!("sync needs a browser window"))?;
        let response: Response = JsFuture::from(window.fetch_with_str_and_init(SYNC_URL, &init))
            .await
            .map_err(offline)?
            .unchecked_into();
        if matches!(response.type_(), ResponseType::Opaqueredirect | ResponseType::Opaque) {
            return Err(SyncTransportError::LoginExpired.into());
        }
        // An error status stands on its own, even if its explanation is cut short or oversized.
        let answer = if response.ok() {
            read_body(&response, MAX_SYNC_RESPONSE_BYTES).await?
        } else {
            read_body(&response, MAX_ERROR_BODY_BYTES).await.unwrap_or_default()
        };
        // HTTP/2 and later have no status text.
        let reason = Some(response.status_text()).filter(|text| !text.is_empty());
        read_answer(response.status(), reason.as_deref().unwrap_or("error"), &answer)
    }
}

impl SyncTransport for BrowserTransport {
    async fn post(&mut self, body: &Value) -> anyhow::Result<Value> {
        let answer = self.fetch(body).await;
        if let Err(error) = &answer {
            log_event("sync", redact_sensitive(&format!("POST /sync failed: {error:#}")));
        }
        answer
    }

    fn answer_too_large(error: &anyhow::Error) -> bool {
        sync_transport_error(error) == Some(&SyncTransportError::AnswerTooLarge)
    }
}

async fn read_body(response: &Response, max_bytes: usize) -> Result<Vec<u8>, SyncTransportError> {
    let mut received = Vec::new();
    let Some(stream) = response.body() else {
        return Ok(received);
    };
    let reader: ReadableStreamDefaultReader = stream.get_reader().unchecked_into();
    loop {
        let chunk = JsFuture::from(reader.read()).await.map_err(offline)?;
        let field = |name: &str| js_sys::Reflect::get(&chunk, &JsValue::from_str(name)).map_err(offline);
        if field("done")?.is_truthy() {
            return Ok(received);
        }
        let bytes = js_sys::Uint8Array::new(&field("value")?);
        if received.len() + bytes.length() as usize > max_bytes {
            JsFuture::from(reader.cancel()).await.ok();
            return Err(SyncTransportError::AnswerTooLarge);
        }
        received.extend(bytes.to_vec());
    }
}

fn offline(error: JsValue) -> SyncTransportError {
    let reason = error
        .dyn_ref::<js_sys::Error>()
        .map_or_else(|| "unknown network error".to_owned(), |error| String::from(error.message()));
    SyncTransportError::Offline(reason)
}
