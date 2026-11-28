//! v4 の HTTP 結合テスト（wiremock）。
//!
//! 住所がパスの 1 区切りとしてエンコードされて届くこと・認証ヘッダーの送り方・
//! google.rpc.Status のエラーの分類を、モックサーバ視点で固定化する。
use gmaps_geocoder::v4::{
    AddressRequest, Auth, Client, DestinationsRequest, Granularity, LatLng, LocationRequest,
    PlaceRequest, PostalAddress, StructureType, TravelMode, Viewport,
};
use gmaps_geocoder::Error;
use reqwest::header::{HeaderMap, HeaderValue};
use wiremock::matchers::{body_json, header, method, path, path_regex, query_param};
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
    Client::new().with_base_url(server.uri())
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

/// 結果1件の最小の形。
fn result(place_id: &str) -> serde_json::Value {
    serde_json::json!({
        "place": format!("places/{place_id}"),
        "placeId": place_id,
        "location": {"latitude": 35.658, "longitude": 139.7016},
        "granularity": "ROOFTOP",
        "formattedAddress": "日本、東京都渋谷区"
    })
}

#[tokio::test]
async fn 郵便の形式の住所と範囲の優先はクエリに展開する() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v4/geocode/address"))
        .and(query_param("address.regionCode", "JP"))
        .and(query_param("address.administrativeArea", "東京都"))
        .and(query_param("address.locality", "渋谷区"))
        .and(query_param("locationBias.rectangle.low.latitude", "35.6"))
        .and(query_param(
            "locationBias.rectangle.high.longitude",
            "139.8",
        ))
        .and(query_param("languageCode", "ja"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({"results": [result("p1")]})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let address = PostalAddress {
        region_code: "JP".into(),
        administrative_area: Some("東京都".into()),
        locality: Some("渋谷区".into()),
        address_lines: vec![
            "渋谷2-24-12".into(),
            "".into(),
            "スクランブルスクエア".into(),
        ],
        ..Default::default()
    };
    let bias = Viewport {
        low: LatLng {
            latitude: 35.6,
            longitude: 139.6,
        },
        high: LatLng {
            latitude: 35.7,
            longitude: 139.8,
        },
    };
    let results = client(&server)
        .geocode_address(
            &bearer(),
            &AddressRequest::postal(&address)
                .language_code("ja")
                .location_bias(bias),
        )
        .await
        .unwrap();
    assert_eq!(results[0].place_id, "p1");
    let raw = server.received_requests().await.unwrap();
    let query = raw[0].url.query().unwrap();
    // 繰り返しの項目は同じ名前を並べ、空の値・未設定の項目は送らない
    assert_eq!(query.matches("address.addressLines=").count(), 2, "{query}");
    assert!(!query.contains("address.postalCode"), "{query}");
    assert!(!query.contains("address.revision"), "{query}");
}

#[tokio::test]
async fn 座標から住所は座標と絞り込みをクエリで送りplus_codeも返す() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v4/geocode/location"))
        .and(query_param("location.latitude", "35.658"))
        .and(query_param("location.longitude", "139.7016"))
        .and(query_param("languageCode", "ja"))
        .and(query_param("regionCode", "jp"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "results": [result("p1")],
            "plusCode": {"globalCode": "8Q7XMPM2+6Q"}
        })))
        .expect(1)
        .mount(&server)
        .await;
    let response = client(&server)
        .geocode_location(
            &bearer(),
            &LocationRequest::new(35.658, 139.7016)
                .language_code("ja")
                .region_code("jp")
                .result_type("locality")
                .result_type("sublocality_level_1")
                .granularity(Granularity::Rooftop)
                .granularity(Granularity::GeometricCenter),
        )
        .await
        .unwrap();
    assert_eq!(response.results.len(), 1);
    assert_eq!(response.plus_code.unwrap().global_code, "8Q7XMPM2+6Q");
    let raw = server.received_requests().await.unwrap();
    let query = raw[0].url.query().unwrap();
    assert!(
        query.contains("types=locality&types=sublocality_level_1"),
        "{query}"
    );
    assert!(
        query.contains("granularity=ROOFTOP&granularity=GEOMETRIC_CENTER"),
        "{query}"
    );
}

#[tokio::test]
async fn place_idは1件の結果をそのまま返す() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v4/geocode/places/ChIJabc"))
        .and(query_param("languageCode", "ja"))
        .respond_with(ResponseTemplate::new(200).set_body_json(result("ChIJabc")))
        .expect(2)
        .mount(&server)
        .await;
    let client = client(&server);
    // ID だけでも、places/ 付きの名前でも同じ場所に届く
    for id in ["ChIJabc", "places/ChIJabc"] {
        let place = client
            .geocode_place(&bearer(), &PlaceRequest::new(id).language_code("ja"))
            .await
            .unwrap();
        assert_eq!(place.place_id, "ChIJabc");
        assert_eq!(place.granularity, Granularity::Rooftop);
    }
    let error = client
        .geocode_place(&bearer(), &PlaceRequest::new("places/"))
        .await
        .unwrap_err();
    assert!(matches!(error, Error::BuildRequest(_)), "{error:?}");
}

#[tokio::test]
async fn 行き先の検索は本文とフィールドの指定を送る() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v4/geocode/destinations"))
        .and(header("x-goog-fieldmask", "*"))
        .and(header("authorization", "Bearer TEST_TOKEN"))
        .and(body_json(serde_json::json!({
            "place": "places/p1",
            "languageCode": "ja",
            "travelModes": ["WALK"]
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "destinations": [{
                "primary": {
                    "place": "places/p1", "placeId": "p1",
                    "displayName": {"text": "渋谷スクランブルスクエア", "languageCode": "ja"},
                    "primaryType": "premise", "types": ["premise"],
                    "structureType": "BUILDING",
                    "location": {"latitude": 35.658, "longitude": 139.7016},
                    "displayPolygon": {"type": "Polygon", "coordinates": []},
                    "addressComponents": [{"longText": "渋谷区", "shortText": "渋谷区", "types": ["locality"]}]
                },
                "entrances": [{"location": {"latitude": 35.6, "longitude": 139.7}, "tags": ["PREFERRED"], "place": "places/p1"}],
                "navigationPoints": [{"navigationPointToken": "t", "travelModes": ["WALK"], "usages": ["DROPOFF", "SOMETHING_NEW"]}],
                "landmarks": [{"tags": ["ADDRESS"], "straightLineDistanceMeters": 12.5, "place": {"placeId": "p2"}}]
            }]
        })))
        .expect(1)
        .mount(&server)
        .await;
    let destinations = client(&server)
        .search_destinations(
            &bearer(),
            &DestinationsRequest::place("p1")
                .language_code("ja")
                .travel_mode(TravelMode::Walk),
        )
        .await
        .unwrap();
    let d = &destinations[0];
    let primary = d.primary.as_ref().unwrap();
    assert_eq!(primary.structure_type, Some(StructureType::Building));
    assert_eq!(primary.component("locality"), Some("渋谷区"));
    assert_eq!(d.entrances[0].tags[0].as_str(), "PREFERRED");
    assert_eq!(d.navigation_points[0].usages[1].as_str(), "SOMETHING_NEW");
    assert_eq!(d.landmarks[0].straight_line_distance_meters, Some(12.5));
}

#[tokio::test]
async fn 行き先の検索は空のフィールド指定を送る前に止める() {
    let server = MockServer::start().await;
    for mask in ["", " ", "bad\nmask"] {
        let error = client(&server)
            .search_destinations(
                &bearer(),
                &DestinationsRequest::place("p1").field_mask(mask),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(error, Error::BuildRequest(_)),
            "{mask:?}: {error:?}"
        );
    }
    let error = client(&server)
        .search_destinations(&bearer(), &DestinationsRequest::address(""))
        .await
        .unwrap_err();
    assert!(matches!(error, Error::BuildRequest(_)), "{error:?}");
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn 有限でない座標と空の郵便住所は送る前に止める() {
    let server = MockServer::start().await;
    let client = client(&server);
    let error = client
        .geocode_location(&bearer(), &LocationRequest::new(f64::NAN, 139.7))
        .await
        .unwrap_err();
    assert!(matches!(error, Error::BuildRequest(_)), "{error:?}");
    let empty = PostalAddress {
        region_code: "JP".into(),
        ..Default::default()
    };
    let error = client
        .geocode_address(&bearer(), &AddressRequest::postal(&empty))
        .await
        .unwrap_err();
    assert!(matches!(error, Error::BuildRequest(_)), "{error:?}");
    let bias = Viewport {
        low: LatLng {
            latitude: 35.6,
            longitude: f64::INFINITY,
        },
        high: LatLng {
            latitude: 35.7,
            longitude: 139.8,
        },
    };
    let error = client
        .geocode_address(&bearer(), &AddressRequest::new("渋谷").location_bias(bias))
        .await
        .unwrap_err();
    assert!(matches!(error, Error::BuildRequest(_)), "{error:?}");
    let error = client
        .search_destinations(&bearer(), &DestinationsRequest::postal(&empty))
        .await
        .unwrap_err();
    assert!(matches!(error, Error::BuildRequest(_)), "{error:?}");
    assert!(server.received_requests().await.unwrap().is_empty());
}
