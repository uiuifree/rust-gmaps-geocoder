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
//! A full run costs about fifteen billed requests. What they check is what a mock server
//! cannot: that Google accepts the requests this module builds, that the responses still
//! fit the model, and that a rejected token stays out of the error.
use gmaps_geocoder::v4::{
    most_precise, AddressRequest, Auth, Client, DestinationsRequest, GeocodeAddressResponse,
    GeocodeLocationResponse, LocationRequest, PlaceFilter, PlaceRequest, PostalAddress,
    SearchDestinationsResponse, StructureType, TravelMode,
};
use gmaps_geocoder::Error;
use reqwest::header::{HeaderMap, HeaderValue};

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
    let client = Client::new();
    let auth = bearer(&token());
    let results = client
        .geocode_address(&auth, &AddressRequest::japan("東京都渋谷区道玄坂1-1-1"))
        .await
        .expect("v4 geocoding failed");
    assert!(!results.is_empty(), "expected at least one result");
    let response = GeocodeAddressResponse { results };
    let again: GeocodeAddressResponse =
        serde_json::from_str(&serde_json::to_string(&response).unwrap()).unwrap();
    assert_eq!(
        response, again,
        "an address response did not survive a round trip"
    );

    let location = client
        .geocode_location(
            &auth,
            &LocationRequest::new(35.6580, 139.6994).language_code("ja"),
        )
        .await
        .expect("reverse geocoding failed");
    let again: GeocodeLocationResponse =
        serde_json::from_str(&serde_json::to_string(&location).unwrap()).unwrap();
    assert_eq!(
        location, again,
        "a location response did not survive a round trip"
    );

    let destinations = SearchDestinationsResponse {
        destinations: client
            .search_destinations(
                &auth,
                &DestinationsRequest::address("東京都渋谷区渋谷2-24-12").language_code("ja"),
            )
            .await
            .expect("destinations search failed"),
    };
    let again: SearchDestinationsResponse =
        serde_json::from_str(&serde_json::to_string(&destinations).unwrap()).unwrap();
    assert_eq!(
        destinations, again,
        "destinations did not survive a round trip"
    );
}

#[tokio::test]
#[ignore = "calls the real Google API (billed); needs GOOGLE_OAUTH_ACCESS_TOKEN"]
async fn 郵便の形式の住所でも同じ場所を引ける() {
    let address = PostalAddress {
        region_code: "JP".into(),
        administrative_area: Some("東京都".into()),
        locality: Some("渋谷区".into()),
        address_lines: vec!["渋谷2-24-12".into()],
        ..Default::default()
    };
    let results = Client::new()
        .geocode_address(
            &bearer(&token()),
            &AddressRequest::postal(&address).language_code("ja"),
        )
        .await
        .expect("structured geocoding failed");
    let best = most_precise(&results).expect("expected at least one result");
    println!("{} [{}]", best.formatted_address, best.granularity);
    assert!(best.granularity.is_street_level(), "{}", best.granularity);
    assert_eq!(best.component("locality"), Some("渋谷区"));
}

#[tokio::test]
#[ignore = "calls the real Google API (billed); needs GOOGLE_OAUTH_ACCESS_TOKEN"]
async fn 座標から住所を引けて絞り込みも効く() {
    let client = Client::new();
    let auth = bearer(&token());
    let all = client
        .geocode_location(
            &auth,
            &LocationRequest::new(35.6580, 139.6994).language_code("ja"),
        )
        .await
        .expect("reverse geocoding failed");
    assert!(!all.results.is_empty(), "expected results");
    assert!(
        all.plus_code.is_some(),
        "expected the plus code of the request"
    );
    println!("{}", all.results[0].formatted_address);
    assert!(all.results[0].formatted_address.contains("渋谷"));

    let localities = client
        .geocode_location(
            &auth,
            &LocationRequest::new(35.6580, 139.6994)
                .language_code("ja")
                .result_type("locality"),
        )
        .await
        .expect("filtered reverse geocoding failed");
    assert!(!localities.results.is_empty(), "expected a locality");
    assert!(
        localities
            .results
            .iter()
            .all(|r| r.types.iter().any(|t| t == "locality")),
        "types=locality did not filter: {:?}",
        localities
            .results
            .iter()
            .map(|r| &r.types)
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
#[ignore = "calls the real Google API (billed); needs GOOGLE_OAUTH_ACCESS_TOKEN"]
async fn place_idで引き直すと同じ場所に戻る() {
    let client = Client::new();
    let auth = bearer(&token());
    let first = client
        .geocode_address(&auth, &AddressRequest::japan("東京都渋谷区渋谷2-24-12"))
        .await
        .expect("v4 geocoding failed");
    let origin = first.first().expect("expected a result");
    let again = client
        .geocode_place(&auth, &PlaceRequest::new(&origin.place).language_code("ja"))
        .await
        .expect("place lookup failed");
    println!(
        "{} => {}",
        origin.formatted_address, again.formatted_address
    );
    assert_eq!(again.place_id, origin.place_id);
    assert!(
        (again.location.latitude - origin.location.latitude).abs() < 0.001
            && (again.location.longitude - origin.location.longitude).abs() < 0.001,
        "place lookup landed somewhere else"
    );
}

#[tokio::test]
#[ignore = "calls the real Google API (billed); needs GOOGLE_OAUTH_ACCESS_TOKEN"]
async fn 行き先の検索で入口と到着地点が返る() {
    let destinations = Client::new()
        .search_destinations(
            &bearer(&token()),
            &DestinationsRequest::address("東京都渋谷区渋谷2-24-12").language_code("ja"),
        )
        .await
        .expect("destinations search failed");
    let d = destinations.first().expect("expected a destination");
    let primary = d.primary.as_ref().expect("expected a primary place");
    println!(
        "{:?}: entrances={} navigation_points={} landmarks={}",
        primary.formatted_address,
        d.entrances.len(),
        d.navigation_points.len(),
        d.landmarks.len()
    );
    assert!(!primary.place_id.is_empty());
    assert!(
        !d.entrances.is_empty() || !d.navigation_points.is_empty(),
        "expected entrances or navigation points for a large building"
    );
}

#[tokio::test]
#[ignore = "calls the real Google API (billed); needs GOOGLE_OAUTH_ACCESS_TOKEN"]
async fn 行き先の検索は郵便の形式と座標の絞り込みでも引ける() {
    let client = Client::new();
    let auth = bearer(&token());
    let address = PostalAddress {
        region_code: "JP".into(),
        administrative_area: Some("東京都".into()),
        locality: Some("渋谷区".into()),
        address_lines: vec!["渋谷2-24-12".into()],
        ..Default::default()
    };
    let by_postal = client
        .search_destinations(
            &auth,
            &DestinationsRequest::postal(&address).language_code("ja"),
        )
        .await
        .expect("destinations by postal address failed");
    assert!(
        !by_postal.is_empty(),
        "expected a destination for the postal address"
    );

    let by_location = client
        .search_destinations(
            &auth,
            &DestinationsRequest::location(35.6579, 139.7041)
                .language_code("ja")
                .travel_mode(TravelMode::Walk)
                .place_filter(PlaceFilter {
                    structure_type: Some(StructureType::Building),
                    addressability: None,
                }),
        )
        .await
        .expect("destinations by location failed");
    println!("by location: {}", by_location.len());
    for d in &by_location {
        if let Some(primary) = &d.primary {
            assert_eq!(
                primary.structure_type,
                Some(StructureType::Building),
                "placeFilter.structureType did not filter: {primary:?}"
            );
        }
    }
}

/// 型ごとの既知の項目と、入れ子の項目がどの型か。
fn known(type_name: &str) -> &'static [(&'static str, Option<&'static str>)] {
    match type_name {
        "GeocodeAddressResponse" => &[("results", Some("GeocodeResult"))],
        "GeocodeLocationResponse" => &[
            ("results", Some("GeocodeResult")),
            ("plusCode", Some("PlusCode")),
        ],
        "SearchDestinationsResponse" => &[("destinations", Some("Destination"))],
        "GeocodeResult" => &[
            ("place", None),
            ("placeId", None),
            ("location", Some("LatLng")),
            ("granularity", None),
            ("viewport", Some("Viewport")),
            ("bounds", Some("Viewport")),
            ("formattedAddress", None),
            ("postalAddress", Some("PostalAddress")),
            ("addressComponents", Some("AddressComponent")),
            ("postalCodeLocalities", Some("LocalizedText")),
            ("types", None),
            ("plusCode", Some("PlusCode")),
        ],
        "Destination" => &[
            ("primary", Some("PlaceView")),
            ("containingPlaces", Some("PlaceView")),
            ("subDestinations", Some("PlaceView")),
            ("landmarks", Some("Landmark")),
            ("entrances", Some("Entrance")),
            ("navigationPoints", Some("NavigationPoint")),
        ],
        "PlaceView" => &[
            ("place", None),
            ("placeId", None),
            ("displayName", Some("LocalizedText")),
            ("primaryType", None),
            ("types", None),
            ("formattedAddress", None),
            ("postalAddress", Some("PostalAddress")),
            ("structureType", None),
            ("location", Some("LatLng")),
            // GeoJSON はそのまま持つので中は見ない
            ("displayPolygon", None),
            ("addressComponents", Some("AddressComponent")),
        ],
        "Landmark" => &[
            ("relationalDescription", Some("LocalizedText")),
            ("tags", None),
            ("straightLineDistanceMeters", None),
            ("travelDistanceMeters", None),
            ("place", Some("PlaceView")),
        ],
        "Entrance" => &[
            ("displayName", Some("LocalizedText")),
            ("location", Some("LatLng")),
            ("tags", None),
            ("place", None),
        ],
        "NavigationPoint" => &[
            ("navigationPointToken", None),
            ("displayName", Some("LocalizedText")),
            ("location", Some("LatLng")),
            ("travelModes", None),
            ("usages", None),
        ],
        "PostalAddress" => &[
            ("revision", None),
            ("regionCode", None),
            ("languageCode", None),
            ("postalCode", None),
            ("sortingCode", None),
            ("administrativeArea", None),
            ("locality", None),
            ("sublocality", None),
            ("addressLines", None),
            ("recipients", None),
            ("organization", None),
        ],
        "AddressComponent" => &[
            ("longText", None),
            ("shortText", None),
            ("types", None),
            ("languageCode", None),
        ],
        "LocalizedText" => &[("text", None), ("languageCode", None)],
        "PlusCode" => &[("globalCode", None), ("compoundCode", None)],
        "Viewport" => &[("low", Some("LatLng")), ("high", Some("LatLng"))],
        "LatLng" => &[("latitude", None), ("longitude", None)],
        other => panic!("unknown type in the test table: {other}"),
    }
}

/// 型の一覧に無い項目を、全件・入れ子までたどって集める。
fn unknown_fields(value: &serde_json::Value, type_name: &str, at: &str, out: &mut Vec<String>) {
    if let Some(items) = value.as_array() {
        for item in items {
            unknown_fields(item, type_name, &format!("{at}[]"), out);
        }
        return;
    }
    let Some(map) = value.as_object() else {
        return;
    };
    let fields = known(type_name);
    for (key, child) in map {
        let path = if at.is_empty() {
            key.clone()
        } else {
            format!("{at}.{key}")
        };
        match fields.iter().find(|(name, _)| name == key) {
            None => out.push(path),
            Some((_, Some(child_type))) => unknown_fields(child, child_type, &path, out),
            Some((_, None)) => {}
        }
    }
}

/// 生の JSON を取り、未対応の項目が無いことを確かめる。
async fn assert_no_unknown_fields(request: reqwest::RequestBuilder, type_name: &str) {
    let raw: serde_json::Value = request
        .bearer_auth(token())
        .send()
        .await
        .expect("raw request failed")
        .json()
        .await
        .expect("raw response was not JSON");
    assert!(
        raw.get("error").is_none(),
        "the raw request was rejected: {raw}"
    );
    let mut missing = Vec::new();
    unknown_fields(&raw, type_name, "", &mut missing);
    missing.sort();
    missing.dedup();
    assert!(
        missing.is_empty(),
        "{type_name}: Google returned fields this crate does not model: {missing:?}. \
         Add them to src/v4/model.rs and to the table in this test."
    );
}

/// Google が返すフィールドをこのクレートが取りこぼしていないかを、4つのメソッドで見る。
///
/// モックでは絶対に落ちないテスト。API 側に項目が増えたらここで気づける。
#[tokio::test]
#[ignore = "calls the real Google API (billed); needs GOOGLE_OAUTH_ACCESS_TOKEN"]
async fn レスポンスに未対応のフィールドが増えていないか確認する() {
    const BASE: &str = "https://geocode.googleapis.com/v4/geocode";
    let http = reqwest::Client::new();
    assert_no_unknown_fields(
        http.get(format!("{BASE}/address/東京都渋谷区道玄坂1-1-1"))
            .query(&[("languageCode", "ja"), ("regionCode", "jp")]),
        "GeocodeAddressResponse",
    )
    .await;
    assert_no_unknown_fields(
        http.get(format!("{BASE}/location")).query(&[
            ("location.latitude", "35.6580"),
            ("location.longitude", "139.6994"),
            ("languageCode", "ja"),
        ]),
        "GeocodeLocationResponse",
    )
    .await;
    let place = Client::new()
        .geocode_address(
            &bearer(&token()),
            &AddressRequest::japan("東京都渋谷区渋谷2-24-12"),
        )
        .await
        .expect("v4 geocoding failed")
        .first()
        .expect("expected a result")
        .place_id
        .clone();
    assert_no_unknown_fields(
        http.get(format!("{BASE}/places/{place}"))
            .query(&[("languageCode", "ja")]),
        "GeocodeResult",
    )
    .await;
    assert_no_unknown_fields(
        http.post(format!("{BASE}/destinations"))
            .header("x-goog-fieldmask", "*")
            .json(&serde_json::json!({"place": format!("places/{place}"), "languageCode": "ja"})),
        "SearchDestinationsResponse",
    )
    .await;
}
