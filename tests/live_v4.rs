//! Live tests against the real Geocoding API v4, authenticated with an OAuth token.
//!
//! Every test here is `#[ignore]`d: `cargo test` skips them, so CI and everyday runs stay
//! offline and free. Run them deliberately with a token from your own Google login
//! impersonating a service account (see "Live checks" in the README):
//!
//! ```sh
//! set -a; . ./.env; set +a
//! GOOGLE_OAUTH_ACCESS_TOKEN="$(gcloud auth print-access-token --impersonate-service-account="$GMAPS_TEST_SERVICE_ACCOUNT")" \
//!   cargo test --test live_v4 -- --ignored --nocapture
//! ```
//!
//! A full run costs a handful of billed requests. What they check is what a mock server
//! cannot: that Google accepts the requests this module builds, that the responses still
//! fit the model, and that a rejected token stays out of the error.
use reqwest::header::{HeaderMap, HeaderValue};
use uiuifree_gmaps_geocoder::v4::{
    most_precise, AddressRequest, Auth, Client, GeocodeAddressResponse,
};
use uiuifree_gmaps_geocoder::Error;

/// 実 API のトークン。無ければ「実行の仕方を間違えた」ので落とす。
fn token() -> String {
    std::env::var("GOOGLE_OAUTH_ACCESS_TOKEN")
        .expect(
            "live tests need a token: GOOGLE_OAUTH_ACCESS_TOKEN=\"$(gcloud auth print-access-token \
             --impersonate-service-account=...)\" cargo test --test live_v4 -- --ignored",
        )
        .trim()
        .to_string()
}

/// Bearer トークンの認証ヘッダー。
fn bearer(token: &str) -> Auth {
    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        HeaderValue::from_str(&format!("Bearer {token}")).expect("token is not a header value"),
    );
    Auth::Headers(headers)
}

#[tokio::test]
#[ignore = "calls the real Google API (billed); needs GOOGLE_OAUTH_ACCESS_TOKEN"]
async fn japanの既定で日本語の住所要素と番地レベルの座標が返る() {
    let results = Client::new()
        .geocode_address(
            &bearer(&token()),
            &AddressRequest::japan("東京都渋谷区渋谷2-24-12"),
        )
        .await
        .expect("v4 geocoding failed");

    let best = most_precise(&results).expect("expected at least one result");
    println!(
        "{} => {}, {} [{}] {:?}",
        best.formatted_address,
        best.location.latitude,
        best.location.longitude,
        best.granularity,
        best.types
    );

    // 渋谷スクランブルスクエア周辺。桁・符号・緯度経度の取り違えはここで落ちる。
    assert!(
        (35.6..35.7).contains(&best.location.latitude)
            && (139.6..139.8).contains(&best.location.longitude),
        "coordinates are not near Shibuya: {:?}",
        best.location
    );
    assert!(
        best.granularity.is_street_level(),
        "expected a street-level match, got {}",
        best.granularity
    );
    // languageCode=ja が効いていれば住所要素は日本語で返る。
    assert_eq!(
        best.component("administrative_area_level_1"),
        Some("東京都")
    );
    assert_eq!(best.component("locality"), Some("渋谷区"));
    assert!(!best.place_id.is_empty(), "placeId should be present");
}

#[tokio::test]
#[ignore = "calls the real Google API (billed); needs GOOGLE_OAUTH_ACCESS_TOKEN"]
async fn 存在しない住所は空になる() {
    let results = Client::new()
        .geocode_address(
            &bearer(&token()),
            &AddressRequest::new("zzqqxx nonexistent place 8f3k2 qqzz"),
        )
        .await
        .expect("no match must not be an error");
    assert!(results.is_empty(), "expected no results, got {results:#?}");
}

#[tokio::test]
#[ignore = "calls the real Google API (billed); needs GOOGLE_OAUTH_ACCESS_TOKEN"]
async fn 無効なトークンはunauthenticatedになりトークンがエラーに出ない() {
    const BAD_TOKEN: &str = "ya29.this-token-is-not-valid-0123456789";
    let error = Client::new()
        .geocode_address(&bearer(BAD_TOKEN), &AddressRequest::japan("東京都渋谷区"))
        .await
        .expect_err("an invalid token must be an error");
    println!("{error}");

    match &error {
        Error::Rpc { http_status, .. } => assert_eq!(*http_status, 401),
        other => panic!("expected Error::Rpc, got {other:?}"),
    }
    assert!(!error.is_retryable(), "401 must not be retryable");
    let rendered = format!("{error} {error:?}");
    assert!(
        !rendered.contains(BAD_TOKEN),
        "the token leaked into the error: {rendered}"
    );
}

#[tokio::test]
#[ignore = "calls the real Google API (billed); needs GOOGLE_OAUTH_ACCESS_TOKEN"]
async fn 実レスポンスはserializeで往復できる() {
    let results = Client::new()
        .geocode_address(
            &bearer(&token()),
            &AddressRequest::japan("東京都渋谷区道玄坂1-1-1"),
        )
        .await
        .expect("v4 geocoding failed");
    assert!(!results.is_empty(), "expected at least one result");

    let response = GeocodeAddressResponse { results };
    let json = serde_json::to_string(&response).expect("serialize failed");
    let again: GeocodeAddressResponse = serde_json::from_str(&json).expect("deserialize failed");
    assert_eq!(
        response, again,
        "a real response did not survive a round trip"
    );
}

/// Google が返すフィールドをこのクレートが取りこぼしていないかを見る。
///
/// モックでは絶対に落ちないテスト。API 側に項目が増えたらここで気づける。
#[tokio::test]
#[ignore = "calls the real Google API (billed); needs GOOGLE_OAUTH_ACCESS_TOKEN"]
async fn レスポンスに未対応のフィールドが増えていないか確認する() {
    const TOP_LEVEL: &[&str] = &["results"];
    const RESULT: &[&str] = &[
        "place",
        "placeId",
        "location",
        "granularity",
        "viewport",
        "bounds",
        "formattedAddress",
        "postalAddress",
        "addressComponents",
        "postalCodeLocalities",
        "types",
        "plusCode",
    ];
    const POSTAL_ADDRESS: &[&str] = &[
        "revision",
        "regionCode",
        "languageCode",
        "postalCode",
        "sortingCode",
        "administrativeArea",
        "locality",
        "sublocality",
        "addressLines",
        "recipients",
        "organization",
    ];
    const ADDRESS_COMPONENT: &[&str] = &["longText", "shortText", "types", "languageCode"];
    const PLUS_CODE: &[&str] = &["globalCode", "compoundCode"];
    const LAT_LNG: &[&str] = &["latitude", "longitude"];
    const VIEWPORT: &[&str] = &["low", "high"];
    const LOCALIZED_TEXT: &[&str] = &["text", "languageCode"];

    let raw: serde_json::Value = reqwest::Client::new()
        .get("https://geocode.googleapis.com/v4/geocode/address/東京都渋谷区道玄坂1-1-1")
        .query(&[("languageCode", "ja"), ("regionCode", "jp")])
        .bearer_auth(token())
        .send()
        .await
        .expect("raw request failed")
        .json()
        .await
        .expect("raw response was not JSON");

    let unknown = |value: &serde_json::Value, known: &[&str], prefix: &str| -> Vec<String> {
        value
            .as_object()
            .map(|map| {
                map.keys()
                    .filter(|k| !known.contains(&k.as_str()))
                    .map(|k| format!("{prefix}{k}"))
                    .collect()
            })
            .unwrap_or_default()
    };

    assert!(
        raw.get("error").is_none(),
        "the raw request was rejected: {raw}"
    );
    let mut missing = unknown(&raw, TOP_LEVEL, "");
    let results = raw
        .get("results")
        .and_then(|r| r.as_array())
        .filter(|r| !r.is_empty())
        .expect("expected at least one result");
    let items = |value: Option<&serde_json::Value>| -> Vec<serde_json::Value> {
        value
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
    };
    // 2件目以降にだけ出る項目もあるので、全件を見る
    for result in results {
        missing.extend(unknown(result, RESULT, "results[]."));
        if let Some(location) = result.get("location") {
            missing.extend(unknown(location, LAT_LNG, "results[].location."));
        }
        for name in ["viewport", "bounds"] {
            if let Some(rect) = result.get(name) {
                missing.extend(unknown(rect, VIEWPORT, &format!("results[].{name}.")));
                for corner in ["low", "high"] {
                    if let Some(point) = rect.get(corner) {
                        missing.extend(unknown(
                            point,
                            LAT_LNG,
                            &format!("results[].{name}.{corner}."),
                        ));
                    }
                }
            }
        }
        if let Some(postal) = result.get("postalAddress") {
            missing.extend(unknown(postal, POSTAL_ADDRESS, "results[].postalAddress."));
        }
        if let Some(plus_code) = result.get("plusCode") {
            missing.extend(unknown(plus_code, PLUS_CODE, "results[].plusCode."));
        }
        for component in items(result.get("addressComponents")) {
            missing.extend(unknown(
                &component,
                ADDRESS_COMPONENT,
                "results[].addressComponents[].",
            ));
        }
        for locality in items(result.get("postalCodeLocalities")) {
            missing.extend(unknown(
                &locality,
                LOCALIZED_TEXT,
                "results[].postalCodeLocalities[].",
            ));
        }
    }
    missing.sort();
    missing.dedup();

    assert!(
        missing.is_empty(),
        "Google returned fields this crate does not model: {missing:?}. \
         Add them to src/v4.rs and to the lists in this test."
    );
}
