//! Failures the browser transport tells apart, because each one asks something different of the user.

/// Why a sync request failed. An unsupported protocol version is reported as
/// [`IncompatibleProtocol`](fern_core::sync::IncompatibleProtocol) instead, as on the desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncTransportError {
    /// No answer arrived: no connection, the server is down, or the request timed out.
    Offline(String),
    /// The server refused the sync token.
    Unauthorized,
    /// A login page in front of the server, such as Cloudflare Access, took over the request.
    LoginExpired,
    /// The answer exceeds the client's size limit.
    AnswerTooLarge,
    /// Any other error status.
    Server { status: u16, message: String },
    /// The server accepted the request but did not answer with JSON.
    InvalidAnswer(String),
}

impl std::fmt::Display for SyncTransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Offline(reason) => write!(f, "the sync server can't be reached: {reason}"),
            Self::Unauthorized => write!(f, "the sync server refused the token"),
            Self::LoginExpired => write!(f, "the login in front of the sync server has expired"),
            Self::AnswerTooLarge => write!(f, "the sync server's answer is too large"),
            Self::Server { message, .. } => write!(f, "{message}"),
            Self::InvalidAnswer(reason) => write!(f, "the sync server's answer is not valid JSON: {reason}"),
        }
    }
}

impl std::error::Error for SyncTransportError {}

/// Returns the underlying [`SyncTransportError`] if `err` (or its source chain) carries one.
pub fn sync_transport_error(err: &anyhow::Error) -> Option<&SyncTransportError> {
    err.chain().find_map(|cause| cause.downcast_ref::<SyncTransportError>())
}

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn read_answer(status: u16, reason: &str, body: &[u8]) -> anyhow::Result<serde_json::Value> {
    match status {
        200..=299 => {
            serde_json::from_slice(body).map_err(|error| SyncTransportError::InvalidAnswer(error.to_string()).into())
        }
        401 => Err(SyncTransportError::Unauthorized.into()),
        426 => Err(crate::answer::incompatible_protocol(&String::from_utf8_lossy(body)).into()),
        _ => {
            let message = crate::answer::error_detail(status, reason, &String::from_utf8_lossy(body));
            Err(SyncTransportError::Server { status, message }.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use desktop_common::sync_types::is_incompatible_protocol;
    use fern_core::sync::{IncompatibleProtocol, SYNC_PROTOCOL_VERSION};

    use super::*;

    fn failure(status: u16, reason: &str, body: &str) -> anyhow::Error {
        read_answer(status, reason, body.as_bytes()).expect_err("the answer must be an error")
    }

    #[test]
    fn answers_map_to_distinct_errors() {
        assert_eq!(read_answer(200, "OK", br#"{"position":4}"#).unwrap()["position"], 4);
        assert_eq!(
            sync_transport_error(&failure(401, "Unauthorized", r#"{"error":"unauthorized"}"#).context("syncing")),
            Some(&SyncTransportError::Unauthorized)
        );
        assert_eq!(
            sync_transport_error(&failure(503, "Service Unavailable", r#"{"error":"database locked"}"#)),
            Some(&SyncTransportError::Server { status: 503, message: "HTTP 503: database locked".into() })
        );
        assert_eq!(
            sync_transport_error(&failure(502, "Bad Gateway", "")),
            Some(&SyncTransportError::Server { status: 502, message: "HTTP 502 Bad Gateway".into() })
        );
        assert!(matches!(
            sync_transport_error(&failure(200, "OK", "<!doctype html>")),
            Some(SyncTransportError::InvalidAnswer(_))
        ));

        let mismatch = failure(426, "Upgrade Required", r#"{"server_protocol":5,"min_protocol":4}"#);
        assert_eq!(sync_transport_error(&mismatch), None);
        assert_eq!(
            is_incompatible_protocol(&mismatch),
            Some(&IncompatibleProtocol { client: SYNC_PROTOCOL_VERSION, server: 5, min_server: 4 })
        );
    }
}
