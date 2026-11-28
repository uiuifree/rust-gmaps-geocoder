//! Calls Geocoding API v4 with an OAuth access token (billed).
//!
//! The token comes from your own Google login impersonating a service account, so no key is
//! shared. Put the service account in a git-ignored `.env` (see "Live checks" in the
//! README), then:
//!
//! ```sh
//! set -a; . ./.env; set +a
//! GOOGLE_OAUTH_ACCESS_TOKEN="$(gcloud auth print-access-token --impersonate-service-account="$GMAPS_TEST_SERVICE_ACCOUNT")" \
//!   cargo run --example geocode_v4 -- "東京都渋谷区渋谷2-24-12"
//! ```
//!
//! Your account needs `roles/iam.serviceAccountTokenCreator` on that service account; the
//! service account needs `roles/serviceusage.serviceUsageConsumer` on its project, where
//! `geocoding-backend.googleapis.com` is enabled. The call is billed to that project.
//!
//! Set `GOOGLE_CLOUD_QUOTA_PROJECT` as well when the token is a user's own (not a service
//! account's): it is sent as `x-goog-user-project`, the project billed for the call.
use reqwest::header::{HeaderMap, HeaderValue};
use uiuifree_gmaps_geocoder::v4::{most_precise, AddressRequest, Auth, Client};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let token = std::env::var("GOOGLE_OAUTH_ACCESS_TOKEN").map_err(|_| {
        "set GOOGLE_OAUTH_ACCESS_TOKEN (e.g. from `gcloud auth print-access-token`)"
    })?;
    let address = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "東京都渋谷区渋谷2-24-12".to_string());
    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        HeaderValue::from_str(&format!("Bearer {}", token.trim()))?,
    );
    if let Some(project) = std::env::var("GOOGLE_CLOUD_QUOTA_PROJECT")
        .ok()
        .filter(|p| !p.trim().is_empty())
    {
        headers.insert(
            "x-goog-user-project",
            HeaderValue::from_str(project.trim())?,
        );
    }
    let results = Client::new()
        .geocode_address(&Auth::Headers(headers), &AddressRequest::japan(&address))
        .await?;
    println!("{} result(s) for {address}", results.len());
    if let Some(best) = most_precise(&results) {
        println!(
            "{}, {} {} {:?} {}",
            best.location.latitude,
            best.location.longitude,
            best.granularity,
            best.types,
            best.formatted_address
        );
    }
    Ok(())
}
