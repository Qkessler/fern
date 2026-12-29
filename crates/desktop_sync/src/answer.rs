//! Reading the sync server's error answers, shared by every transport.

use fern_core::sync::{IncompatibleProtocol, MIN_SYNC_PROTOCOL_VERSION, SYNC_PROTOCOL_VERSION};
use serde_json::Value;

pub(crate) fn incompatible_protocol(body: &str) -> IncompatibleProtocol {
    let parsed = serde_json::from_str::<Value>(body).ok();
    let version = |field: &str| {
        let number = parsed.as_ref()?.get(field)?.as_u64()?;
        u32::try_from(number).ok()
    };
    IncompatibleProtocol {
        client: SYNC_PROTOCOL_VERSION,
        server: version("server_protocol").or_else(|| version("protocol")).unwrap_or(0),
        min_server: version("min_protocol").unwrap_or(MIN_SYNC_PROTOCOL_VERSION),
    }
}

pub(crate) fn error_detail(status: u16, reason: &str, body: &str) -> String {
    let json_error = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| value.get("error").and_then(Value::as_str).map(str::to_owned));
    match json_error {
        Some(message) if !message.trim().is_empty() => format!("HTTP {status}: {}", message.trim()),
        _ => {
            let trimmed = body.trim();
            if trimmed.is_empty() {
                format!("HTTP {status} {reason}")
            } else {
                let snippet: String = trimmed.chars().take(200).collect();
                format!("HTTP {status} {reason}: {snippet}")
            }
        }
    }
}
