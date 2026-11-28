//! v4 の HTTP 結合テスト（wiremock）。
//!
//! 住所がパスの 1 区切りとしてエンコードされて届くこと・認証ヘッダーの送り方・
//! google.rpc.Status のエラーの分類を、モックサーバ視点で固定化する。
use reqwest::header::{HeaderMap, HeaderValue};
use uiuifree_gmaps_geocoder::v4::{AddressRequest, Auth, Client, Granularity};
use uiuifree_gmaps_geocoder::Error;
use wiremock::matchers::{header, method, path_regex, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// 日本の住所の応答（v4 の形）。
fn ok_body() -> serde_json::Value {
    serde_json::json!({
        "results": [{
            "place": "//places.googleapis.com/places/p1",
            "placeId": "p1",
            "location": {"latitude": 35.658, "longitude": 139.6994},
            "granularity": "ROOFTOP",
            "viewport": {
                "low": {"latitude": 35.65, "longitude": 139.69},
                "high": {"latitude": 35.66, "longitude": 139.70}
            },
            "formattedAddress": "日本、〒150-0002 東京都渋谷区渋谷２丁目２４−１２",
            "postalAddress": {
                "regionCode": "JP",
                "languageCode": "ja",
                "postalCode": "150-0002",
                "administrativeArea": "東京都",
                "locality": "渋谷区",
                "addressLines": ["渋谷２丁目２４−１２"]
            },
            "addressComponents": [
                {"longText": "東京都", "shortText": "東京都", "types": ["administrative_area_level_1", "political"], "languageCode": "ja"},
                {"longText": "渋谷区", "shortText": "渋谷区", "types": ["locality", "political"]}
            ],
            "types": ["premise", "street_address"],
            "plusCode": {"globalCode": "8Q7XMPM2+6Q", "compoundCode": "MPM2+6Q 渋谷区、東京都"}
        }]
    })
}

fn client(server: &MockServer) -> Client {
    Client::new().with_base_url(format!("{}/v4/geocode/address", server.uri()))
}

fn bearer() -> Auth {
    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        HeaderValue::from_static("Bearer TEST_TOKEN"),
    );
    headers.insert(
        "x-goog-user-project",
        HeaderValue::from_static("billing-project"),
    );
    Auth::Headers(headers)
}

#[tokio::test]
async fn 住所はパスの1区切りとして届き_日本向けの既定が付く() {
    let server = MockServer::start().await;
    // スラッシュを含む住所も 1 区切り（%2F）で届くこと
    Mock::given(method("GET"))
        .and(path_regex("^/v4/geocode/address/[^/]+$"))
        .and(query_param("languageCode", "ja"))
        .and(query_param("regionCode", "jp"))
        .and(header("authorization", "Bearer TEST_TOKEN"))
        .and(header("x-goog-user-project", "billing-project"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ok_body()))
        .expect(1)
        .mount(&server)
        .await;
    let results = client(&server)
        .geocode_address(
            &bearer(),
            &AddressRequest::japan("東京都渋谷区渋谷2-24-12 A/B棟"),
        )
        .await
        .unwrap();
    let r = &results[0];
    assert_eq!(r.granularity, Granularity::Rooftop);
    assert_eq!(r.location.latitude, 35.658);
    assert_eq!(r.component("administrative_area_level_1"), Some("東京都"));
    assert_eq!(r.component("locality"), Some("渋谷区"));
    assert_eq!(r.component("route"), None);
    assert_eq!(
        r.postal_address
            .as_ref()
            .unwrap()
            .administrative_area
            .as_deref(),
        Some("東京都")
    );
    let raw = server.received_requests().await.unwrap();
    assert!(
        raw[0].url.path().ends_with("2-24-12%20A%2FB%E6%A3%9F"),
        "{}",
        raw[0].url
    );
}

#[tokio::test]
async fn apiキーはヘッダーで送りurlに載せない() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(header("x-goog-api-key", "TEST_KEY"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
        .expect(1)
        .mount(&server)
        .await;
    let results = client(&server)
        .geocode_address(
            &Auth::ApiKey("TEST_KEY".into()),
            &AddressRequest::new("nowhere"),
        )
        .await
        .unwrap();
    assert!(results.is_empty());
    let raw = server.received_requests().await.unwrap();
    assert_eq!(raw[0].url.query(), None);
}

#[tokio::test]
async fn エラーはrpcとして分類する() {
    for (code, status, retryable) in [
        (401, "UNAUTHENTICATED", false),
        (403, "PERMISSION_DENIED", false),
        (429, "RESOURCE_EXHAUSTED", true),
        (503, "UNAVAILABLE", true),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(code).set_body_json(serde_json::json!({
                    "error": {"code": code, "message": "m", "status": status}
                })),
            )
            .mount(&server)
            .await;
        let error = client(&server)
            .geocode_address(&bearer(), &AddressRequest::new("x"))
            .await
            .unwrap_err();
        assert!(
            matches!(&error, Error::Rpc { http_status, status: s, .. } if *http_status == code && s == status),
            "{error:?}"
        );
        assert_eq!(error.is_retryable(), retryable, "{code}");
    }
}

#[tokio::test]
async fn 使えないurlとキーは送る前に止める() {
    let bad_url = Client::new().with_base_url("mailto:a@example.com");
    let error = bad_url
        .geocode_address(&Auth::ApiKey("k".into()), &AddressRequest::new("x"))
        .await
        .unwrap_err();
    assert!(matches!(error, Error::BuildRequest(_)) && !error.is_retryable());
    let unparsable = Client::new().with_base_url("not a url");
    assert!(matches!(
        unparsable
            .geocode_address(&Auth::ApiKey("k".into()), &AddressRequest::new("x"))
            .await,
        Err(Error::BuildRequest(_))
    ));
    let bad_key = Client::new()
        .geocode_address(&Auth::ApiKey("bad\nkey".into()), &AddressRequest::new("x"))
        .await
        .unwrap_err();
    assert!(matches!(bad_key, Error::BuildRequest(_)));
}

#[tokio::test]
async fn リダイレクトには従わずapiキーをほかのホストへ送らない() {
    let elsewhere = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ok_body()))
        .expect(0)
        .mount(&elsewhere)
        .await;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(302).insert_header("location", elsewhere.uri().as_str()),
        )
        .expect(1)
        .mount(&server)
        .await;
    let error = client(&server)
        .geocode_address(&Auth::ApiKey("TEST_KEY".into()), &AddressRequest::new("x"))
        .await
        .unwrap_err();
    assert!(
        matches!(
            &error,
            Error::Rpc {
                http_status: 302,
                ..
            }
        ) && !error.is_retryable(),
        "{error:?}"
    );
    assert!(elsewhere.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn 空の住所は送る前に止める() {
    let server = MockServer::start().await;
    for address in ["", "   "] {
        let error = client(&server)
            .geocode_address(&bearer(), &AddressRequest::new(address))
            .await
            .unwrap_err();
        assert!(matches!(error, Error::BuildRequest(_)), "{error:?}");
    }
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn 中身の無いエラー本文は本文の先頭を残す() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(502).set_body_string(r#"{"error":{}}"#))
        .mount(&server)
        .await;
    let error = client(&server)
        .geocode_address(&bearer(), &AddressRequest::new("x"))
        .await
        .unwrap_err();
    assert!(
        matches!(&error, Error::Rpc { status, message, .. } if status.is_empty() && message == r#"{"error":{}}"#),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        r#"geocoding API v4 error: HTTP 502: {"error":{}}"#
    );
}

#[test]
fn クライアントのdebugに注入したクライアントの既定ヘッダーを出さない() {
    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        HeaderValue::from_static("Bearer SECRET_TOKEN"),
    );
    let http = reqwest::Client::builder()
        .default_headers(headers)
        .build()
        .unwrap();
    let rendered = format!("{:?}", Client::with_http_client(http));
    assert!(!rendered.contains("SECRET_TOKEN"), "{rendered}");
    assert!(rendered.contains("geocode.googleapis.com"), "{rendered}");
}
