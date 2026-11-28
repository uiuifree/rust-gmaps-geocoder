//! The error type returned by every fallible call in this crate.
use crate::types::GeocodeStatus;
use thiserror::Error;

/// Anything that can go wrong while geocoding.
///
/// Note what is *not* an error: `ZERO_RESULTS` (Google found no match) comes back as an
/// empty `Vec`, not an `Err`.
///
/// `#[non_exhaustive]`, so matching on it needs a `_` arm; new variants can be added
/// without a breaking change.
///
/// ```no_run
/// # async fn run(client: &gmaps_geocoder::GeocodingClient, address: &str) {
/// use gmaps_geocoder::{Error, GeocodeStatus};
///
/// match client.geocode(address).await {
///     Ok(results) if results.is_empty() => { /* no match — not an error */ }
///     Ok(results) => { /* use results */ }
///     // Bad key, API not enabled, billing off: retrying cannot fix it.
///     Err(Error::Api { status: GeocodeStatus::RequestDenied, message }) => {
///         eprintln!("denied: {message:?}");
///     }
///     // Temporary: back off and try again, on whatever schedule suits the caller.
///     Err(e) if e.is_retryable() => eprintln!("temporary failure: {e}"),
///     Err(e) => eprintln!("{e}"),
/// }
/// # }
/// ```
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// Transport-level failure from `reqwest`: connection refused, TLS problem, timeout,
    /// an undecodable body, or — on the classic endpoint — a non-success HTTP status (429,
    /// 5xx, …). (In [v4](crate::v4) a non-success status is [`Error::Rpc`].)
    ///
    /// The URL is removed from the wrapped `reqwest::Error` on conversion
    /// (`without_url()`) because it carries the `key=` query parameter. Without that,
    /// `Display`/`Debug` on this error would print your API key straight into the logs.
    /// Because of that stripping, this error is safe to log as-is.
    #[error("HTTP request failed: {0}")]
    Http(#[source] reqwest::Error),

    /// The API answered with a `status` other than `OK` or `ZERO_RESULTS` — for example
    /// `OVER_QUERY_LIMIT`, `REQUEST_DENIED`, `INVALID_REQUEST` or `UNKNOWN_ERROR`.
    ///
    /// See [`GeocodeStatus`] for what each one means and
    /// [`is_retryable`](Error::is_retryable) for which ones are worth another attempt.
    #[error("geocoding API error: status={status}{}", .message.as_deref().map(|m| format!(" ({m})")).unwrap_or_default())]
    Api {
        /// The `status` string Google returned, as a typed value.
        status: GeocodeStatus,
        /// Google's `error_message`, when the response carried one.
        message: Option<String>,
    },

    /// [v4](crate::v4) only: Google answered with a non-success HTTP status and a
    /// `google.rpc.Status` body — for example 401 `UNAUTHENTICATED` (expired token),
    /// 403 `PERMISSION_DENIED` (API not enabled, no `serviceusage.services.use` on the
    /// quota project), 429 `RESOURCE_EXHAUSTED` or 503 `UNAVAILABLE`.
    ///
    /// `status` is empty when the body was not a `google.rpc.Status` (then `message`
    /// holds the start of the raw body).
    #[error("geocoding API v4 error: HTTP {http_status}{}: {message}", if status.is_empty() { String::new() } else { format!(" {status}") })]
    Rpc {
        /// The HTTP status code.
        http_status: u16,
        /// The `google.rpc.Code` name (`PERMISSION_DENIED`, …).
        status: String,
        /// Google's error message.
        message: String,
    },

    /// [v4](crate::v4) only: the request could not be built — an empty address, postal
    /// address, place ID or field mask; non-finite coordinates; a `place_filter` on a
    /// destinations query that is not a location; a base URL that cannot take a path; or an
    /// API key that is not a valid header value. Nothing was sent. Never retryable.
    #[error("could not build the geocoding request: {0}")]
    BuildRequest(String),
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        // API キー入りの URL をエラーから除去する（doc コメント参照）。
        Error::Http(e.without_url())
    }
}

impl Error {
    /// Whether backing off and trying again could plausibly succeed.
    ///
    /// - [`Error::Http`] — timeouts, connection failures, HTTP 429 and HTTP 5xx.
    /// - [`Error::Api`] — `OVER_QUERY_LIMIT` and `UNKNOWN_ERROR`, the two statuses Google
    ///   itself tells clients to retry with exponential backoff.
    /// - [`Error::Rpc`] (v4) — HTTP 429, 500, 502, 503 and 504 only (not every 5xx: 501
    ///   `NOT_IMPLEMENTED` will not change on another attempt).
    ///
    /// Everything else (`REQUEST_DENIED`, `INVALID_REQUEST`, `OVER_DAILY_LIMIT`, a 4xx
    /// other than 429 — including v4's 401 `UNAUTHENTICATED` and 403 `PERMISSION_DENIED` —,
    /// a JSON decoding failure, [`Error::BuildRequest`]) is a configuration or request
    /// problem that another attempt will not fix.
    ///
    /// This crate never retries on your behalf, so this is the hook for whatever retry or
    /// queueing layer you already have: back off and try again when it returns `true`,
    /// surface the failure when it returns `false`.
    pub fn is_retryable(&self) -> bool {
        match self {
            Error::Http(e) => {
                e.is_timeout()
                    || e.is_connect()
                    || e.status().is_some_and(|s| {
                        s == reqwest::StatusCode::TOO_MANY_REQUESTS || s.is_server_error()
                    })
            }
            Error::Api { status, .. } => status.is_retryable(),
            Error::Rpc { http_status, .. } => {
                *http_status == 429 || matches!(http_status, 500 | 502 | 503 | 504)
            }
            Error::BuildRequest(_) => false,
        }
    }
}
