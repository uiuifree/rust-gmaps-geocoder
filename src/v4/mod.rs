//! Geocoding API **v4** (`geocode.googleapis.com/v4`), with an API key *or* an OAuth 2.0
//! access token.
//!
//! The classic endpoint (`maps.googleapis.com/maps/api/geocode/json`, the rest of this
//! crate) accepts API keys only. v4 also accepts OAuth tokens, so a team can call it with
//! each member's own Google login — typically through Application Default Credentials and
//! service-account impersonation — instead of sharing a key.
//!
//! Every stable v4 method is covered:
//!
//! | Lookup | Method | Endpoint |
//! | --- | --- | --- |
//! | Address → coordinates | [`Client::geocode_address`] | `GET /v4/geocode/address[/{addressQuery}]` |
//! | Coordinates → address | [`Client::geocode_location`] | `GET /v4/geocode/location` |
//! | Place ID → address and coordinates | [`Client::geocode_place`] | `GET /v4/geocode/places/{placeId}` |
//! | Destinations (entrances, navigation points, landmarks) | [`Client::search_destinations`] | `POST /v4/geocode/destinations` |
//!
//! (`GET /v4/geocode/location/{locationQuery}` is the same lookup as
//! `geocode_location` with the coordinates in the path; this module always sends them as
//! query parameters.)
//!
//! This module only builds and sends the HTTP request. **Getting a token is up to you**:
//! pass the headers your auth library produces (for example
//! `google_cloud_auth::credentials::Credentials::headers`, which already contains
//! `authorization` and, when a quota project is configured, `x-goog-user-project`) as
//! [`Auth::Headers`]. Tokens expire, so fetch fresh headers per request and let your auth
//! library cache them.
//!
//! ```no_run
//! # async fn run(headers: reqwest::header::HeaderMap) -> Result<(), gmaps_geocoder::Error> {
//! use gmaps_geocoder::v4::{most_precise, AddressRequest, Auth, Client, LocationRequest};
//!
//! let client = Client::new();
//! let auth = Auth::Headers(headers);
//!
//! let results = client
//!     .geocode_address(&auth, &AddressRequest::japan("東京都渋谷区渋谷2-24-12"))
//!     .await?;
//! if let Some(best) = most_precise(&results) {
//!     println!("{} {} {}", best.location.latitude, best.location.longitude, best.granularity);
//! }
//!
//! let here = client
//!     .geocode_location(&auth, &LocationRequest::new(35.658, 139.7016).language_code("ja"))
//!     .await?;
//! println!("{:?}", here.results.first().map(|r| &r.formatted_address));
//! # Ok(())
//! # }
//! ```
mod model;
mod request;

pub use model::{
    most_precise, AddressComponent, Addressability, Destination, Entrance, EntranceTag,
    GeocodeAddressResponse, GeocodeLocationResponse, GeocodeResult, Granularity, Landmark,
    LandmarkTag, LatLng, LocalizedText, NavigationPoint, NavigationPointUsage, PlaceFilter,
    PlaceView, PlusCode, PostalAddress, SearchDestinationsResponse, StructureType, TravelMode,
    Viewport,
};
pub use request::{AddressRequest, DestinationsRequest, LocationRequest, PlaceRequest};

use crate::error::Error;
use request::{AddressQuery, DestinationQuery};
use reqwest::header::{HeaderMap, HeaderValue};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::time::Duration;

/// The v4 API root; method paths (`/v4/geocode/…`) are appended to it.
const DEFAULT_BASE_URL: &str = "https://geocode.googleapis.com";

/// How a v4 request authenticates.
///
/// `Debug` never prints the key or header values.
#[derive(Clone)]
pub enum Auth {
    /// An API key, sent in the `X-Goog-Api-Key` header (never in the URL).
    ApiKey(String),
    /// Ready-made auth headers, e.g. `authorization: Bearer …` plus
    /// `x-goog-user-project: <billing project>`. Sent as given.
    Headers(HeaderMap),
}

/// キーとトークンを出さない手動実装（derive すると Debug に資格情報が漏れる）。
impl std::fmt::Debug for Auth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Auth::ApiKey(_) => f.write_str("ApiKey([REDACTED])"),
            Auth::Headers(headers) => f
                .debug_tuple("Headers")
                .field(&headers.keys().collect::<Vec<_>>())
                .finish(),
        }
    }
}

/// An async client for Geocoding API v4. `clone` is cheap (shared connection pool).
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base_url: String,
}

/// 内部の reqwest::Client を出さない手動実装（注入されたクライアントの既定ヘッダーに
/// 資格情報があると、derive した Debug に値が出る）。
impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("base_url", &self.base_url)
            .finish_non_exhaustive()
    }
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    /// A client with a default HTTP client: 10 second total timeout, and **redirects are not
    /// followed** (a redirect comes back as [`Error::Rpc`] with its 3xx status). Following
    /// one to another host would forward the `X-Goog-Api-Key` header there, because
    /// `reqwest` only strips `Authorization` and cookies on a cross-host redirect.
    ///
    /// # Panics
    ///
    /// If the platform TLS stack cannot be initialised at all, which is the only way
    /// building the default `reqwest::Client` can fail.
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("building the default HTTP client cannot fail");
        Self::with_http_client(http)
    }

    /// A client that uses a `reqwest::Client` you configured yourself (no timeout is
    /// imposed here). With [`Auth::ApiKey`], build it with
    /// `.redirect(reqwest::redirect::Policy::none())` (as [`Client::new`] does) unless you
    /// want the key sent wherever a redirect points.
    pub fn with_http_client(http: reqwest::Client) -> Self {
        Self {
            http,
            base_url: DEFAULT_BASE_URL.to_string(),
        }
    }

    /// Send requests somewhere other than Google (a mock server in tests). Give the API
    /// root (`http://127.0.0.1:1234`); the method paths (`/v4/geocode/…`) are appended.
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// Address → coordinates. No match is an empty `Vec`, not an error.
    ///
    /// # Errors
    ///
    /// [`Error::Rpc`] when Google answers with a non-success HTTP status (bad token,
    /// API not enabled, missing `serviceusage.services.use` on the quota project, quota
    /// exceeded, …); [`Error::Http`] for transport failures or an undecodable body;
    /// [`Error::BuildRequest`] when the one-line address is empty, the base URL cannot take a
    /// path or the API key is not a valid header value (nothing is sent). One attempt is
    /// made; use [`Error::is_retryable`].
    pub async fn geocode_address(
        &self,
        auth: &Auth,
        request: &AddressRequest<'_>,
    ) -> Result<Vec<GeocodeResult>, Error> {
        let mut url = match request.query {
            AddressQuery::Text(address) => {
                if address.trim().is_empty() {
                    return Err(Error::BuildRequest("the address is empty".to_string()));
                }
                self.url(&["v4", "geocode", "address", address])?
            }
            AddressQuery::Postal(address) => {
                if postal_is_empty(address) {
                    return Err(Error::BuildRequest(
                        "the postal address is empty".to_string(),
                    ));
                }
                self.url(&["v4", "geocode", "address"])?
            }
        };
        let mut query = Query::default();
        if let AddressQuery::Postal(address) = request.query {
            query.postal("address", address);
        }
        query.codes(request.language_code, request.region_code);
        if let Some(rect) = request.location_bias {
            finite(rect.low)?;
            finite(rect.high)?;
            for (corner, point) in [("low", rect.low), ("high", rect.high)] {
                let prefix = format!("locationBias.rectangle.{corner}");
                query.put(&format!("{prefix}.latitude"), &point.latitude.to_string());
                query.put(&format!("{prefix}.longitude"), &point.longitude.to_string());
            }
        }
        query.apply(&mut url);
        let response: GeocodeAddressResponse = self.get(auth, url).await?;
        Ok(response.results)
    }

    /// Coordinates → address. No match is an empty `results`, not an error.
    ///
    /// # Errors
    ///
    /// As for [`geocode_address`](Self::geocode_address) (no empty-address case).
    pub async fn geocode_location(
        &self,
        auth: &Auth,
        request: &LocationRequest<'_>,
    ) -> Result<GeocodeLocationResponse, Error> {
        finite(request.location)?;
        let mut url = self.url(&["v4", "geocode", "location"])?;
        let mut query = Query::default();
        query.put("location.latitude", &request.location.latitude.to_string());
        query.put(
            "location.longitude",
            &request.location.longitude.to_string(),
        );
        query.codes(request.language_code, request.region_code);
        for place_type in &request.types {
            query.put("types", place_type);
        }
        for granularity in &request.granularities {
            query.put("granularity", granularity.as_str());
        }
        query.apply(&mut url);
        self.get(auth, url).await
    }

    /// Place ID → address and coordinates. One result, not a list.
    ///
    /// # Errors
    ///
    /// As for [`geocode_address`](Self::geocode_address); an unknown Place ID is an
    /// [`Error::Rpc`] from Google, and an empty one is [`Error::BuildRequest`].
    pub async fn geocode_place(
        &self,
        auth: &Auth,
        request: &PlaceRequest<'_>,
    ) -> Result<GeocodeResult, Error> {
        if request.place_id.trim().is_empty() {
            return Err(Error::BuildRequest("the place ID is empty".to_string()));
        }
        let mut url = self.url(&["v4", "geocode", "places", request.place_id])?;
        let mut query = Query::default();
        query.codes(request.language_code, request.region_code);
        query.apply(&mut url);
        self.get(auth, url).await
    }

    /// Destinations: the place plus its entrances, navigation points (drop-off, pick-up,
    /// parking), landmarks and containing / contained places. No match is an empty `Vec`.
    ///
    /// # Errors
    ///
    /// As for [`geocode_address`](Self::geocode_address); [`Error::BuildRequest`] also when
    /// the query (place ID, address) or the field mask is empty, or a
    /// [`place_filter`](DestinationsRequest::place_filter) is set on a non-location query.
    pub async fn search_destinations(
        &self,
        auth: &Auth,
        request: &DestinationsRequest<'_>,
    ) -> Result<Vec<Destination>, Error> {
        let url = self.url(&["v4", "geocode", "destinations"])?;
        let body = destinations_body(request)?;
        let mask = HeaderValue::from_str(request.field_mask)
            .ok()
            .filter(|_| !request.field_mask.trim().is_empty())
            .ok_or_else(|| Error::BuildRequest("the field mask is empty or invalid".to_string()))?;
        let mut headers = auth_headers(auth)?;
        headers.insert("x-goog-fieldmask", mask);
        let response = self
            .http
            .post(url)
            .headers(headers)
            .json(&body)
            .send()
            .await?;
        let parsed: SearchDestinationsResponse = decode(response).await?;
        Ok(parsed.destinations)
    }

    /// 接続先の根元にパスの区切りを足す（各区切りはパーセントエンコードされる）。
    fn url(&self, segments: &[&str]) -> Result<reqwest::Url, Error> {
        let mut url =
            reqwest::Url::parse(&self.base_url).map_err(|e| Error::BuildRequest(e.to_string()))?;
        url.path_segments_mut()
            .map_err(|()| Error::BuildRequest(self.base_url.clone()))?
            .pop_if_empty()
            .extend(segments);
        Ok(url)
    }

    /// GET して JSON を読む。
    async fn get<T: DeserializeOwned>(&self, auth: &Auth, url: reqwest::Url) -> Result<T, Error> {
        let response = self
            .http
            .get(url)
            .headers(auth_headers(auth)?)
            .send()
            .await?;
        decode(response).await
    }
}

/// 成功なら JSON を読み、失敗なら google.rpc.Status として読む。
async fn decode<T: DeserializeOwned>(response: reqwest::Response) -> Result<T, Error> {
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(rpc_error(status.as_u16(), &body));
    }
    Ok(response.json().await?)
}

/// クエリの組み立て（空の値は送らない。繰り返しの項目は同じ名前を並べる）。
#[derive(Default)]
struct Query(Vec<(String, String)>);

impl Query {
    fn put(&mut self, name: &str, value: &str) {
        if !value.is_empty() {
            self.0.push((name.to_string(), value.to_string()));
        }
    }

    /// languageCode / regionCode。
    fn codes(&mut self, language_code: Option<&str>, region_code: Option<&str>) {
        self.put("languageCode", language_code.unwrap_or_default());
        self.put("regionCode", region_code.unwrap_or_default());
    }

    /// 郵便の形式の住所を `{prefix}.{項目}` に展開する。
    fn postal(&mut self, prefix: &str, address: &PostalAddress) {
        if address.revision != 0 {
            self.put(&format!("{prefix}.revision"), &address.revision.to_string());
        }
        self.put(&format!("{prefix}.regionCode"), &address.region_code);
        for (name, value) in [
            ("languageCode", &address.language_code),
            ("postalCode", &address.postal_code),
            ("sortingCode", &address.sorting_code),
            ("administrativeArea", &address.administrative_area),
            ("locality", &address.locality),
            ("sublocality", &address.sublocality),
            ("organization", &address.organization),
        ] {
            self.put(
                &format!("{prefix}.{name}"),
                value.as_deref().unwrap_or_default(),
            );
        }
        for line in &address.address_lines {
            self.put(&format!("{prefix}.addressLines"), line);
        }
        for recipient in &address.recipients {
            self.put(&format!("{prefix}.recipients"), recipient);
        }
    }

    /// URL に付ける（何も無ければ `?` も付けない）。
    fn apply(self, url: &mut reqwest::Url) {
        if !self.0.is_empty() {
            url.query_pairs_mut().extend_pairs(self.0);
        }
    }
}

/// 座標が有限の数か（NaN・無限大は、クエリでは "NaN"、JSON では null として送られてしまう）。
fn finite(point: LatLng) -> Result<(), Error> {
    if point.latitude.is_finite() && point.longitude.is_finite() {
        return Ok(());
    }
    Err(Error::BuildRequest(format!(
        "coordinates must be finite numbers: {}, {}",
        point.latitude, point.longitude
    )))
}

/// 場所を特定する項目（郵便番号・都道府県・市区町村・町域・住所の行・組織名）が1つも無いか。
fn postal_is_empty(address: &PostalAddress) -> bool {
    let filled = |value: &Option<String>| value.as_deref().is_some_and(|v| !v.trim().is_empty());
    !(filled(&address.postal_code)
        || filled(&address.administrative_area)
        || filled(&address.locality)
        || filled(&address.sublocality)
        || filled(&address.organization)
        || address
            .address_lines
            .iter()
            .any(|line| !line.trim().is_empty()))
}

/// 郵便の形式の住所を JSON 本文にする（クエリと同じく、空の項目は送らない）。
fn postal_json(address: &PostalAddress) -> Value {
    let mut map = Map::new();
    if address.revision != 0 {
        map.insert("revision".into(), json!(address.revision));
    }
    let mut put = |name: &str, value: &str| {
        if !value.is_empty() {
            map.insert(name.into(), json!(value));
        }
    };
    put("regionCode", &address.region_code);
    for (name, value) in [
        ("languageCode", &address.language_code),
        ("postalCode", &address.postal_code),
        ("sortingCode", &address.sorting_code),
        ("administrativeArea", &address.administrative_area),
        ("locality", &address.locality),
        ("sublocality", &address.sublocality),
        ("organization", &address.organization),
    ] {
        put(name, value.as_deref().unwrap_or_default());
    }
    for (name, values) in [
        ("addressLines", &address.address_lines),
        ("recipients", &address.recipients),
    ] {
        let values: Vec<&String> = values.iter().filter(|v| !v.is_empty()).collect();
        if !values.is_empty() {
            map.insert(name.into(), json!(values));
        }
    }
    Value::Object(map)
}

/// 行き先の検索の本文を組み立てる。
fn destinations_body(request: &DestinationsRequest<'_>) -> Result<Value, Error> {
    if request.place_filter.is_some() && !matches!(request.query, DestinationQuery::Location(_)) {
        return Err(Error::BuildRequest(
            "place_filter applies to location queries only".to_string(),
        ));
    }
    let empty = |what: &str| Error::BuildRequest(format!("the {what} is empty"));
    let mut body = Map::new();
    match request.query {
        DestinationQuery::Place(place_id) => {
            if place_id.trim().is_empty() {
                return Err(empty("place ID"));
            }
            body.insert("place".into(), json!(format!("places/{place_id}")));
        }
        DestinationQuery::Address(address) => {
            if address.trim().is_empty() {
                return Err(empty("address"));
            }
            body.insert("addressQuery".into(), json!({ "addressQuery": address }));
        }
        DestinationQuery::Postal(address) => {
            if postal_is_empty(address) {
                return Err(empty("postal address"));
            }
            body.insert(
                "addressQuery".into(),
                json!({ "address": postal_json(address) }),
            );
        }
        DestinationQuery::Location(location) => {
            finite(location)?;
            let mut query = Map::new();
            query.insert("location".into(), json!(location));
            if let Some(filter) = &request.place_filter {
                let mut f = Map::new();
                if let Some(structure_type) = &filter.structure_type {
                    f.insert("structureType".into(), json!(structure_type));
                }
                if let Some(addressability) = &filter.addressability {
                    f.insert("addressability".into(), json!(addressability));
                }
                query.insert("placeFilter".into(), Value::Object(f));
            }
            body.insert("locationQuery".into(), Value::Object(query));
        }
    }
    if let Some(code) = request.language_code {
        body.insert("languageCode".into(), json!(code));
    }
    if let Some(code) = request.region_code {
        body.insert("regionCode".into(), json!(code));
    }
    if !request.travel_modes.is_empty() {
        body.insert("travelModes".into(), json!(request.travel_modes));
    }
    Ok(Value::Object(body))
}

/// 認証ヘッダーを組み立てる。値は sensitive にして reqwest のログに出さない。
fn auth_headers(auth: &Auth) -> Result<HeaderMap, Error> {
    let mut headers = match auth {
        Auth::ApiKey(key) => {
            let mut headers = HeaderMap::new();
            let value = HeaderValue::from_str(key).map_err(|_| {
                Error::BuildRequest("API key is not a valid header value".to_string())
            })?;
            headers.insert("x-goog-api-key", value);
            headers
        }
        Auth::Headers(headers) => headers.clone(),
    };
    for value in headers.values_mut() {
        value.set_sensitive(true);
    }
    Ok(headers)
}

/// google.rpc.Status 形式のエラー本文を読む（読めなければ本文の先頭をそのまま載せる）。
fn rpc_error(http_status: u16, body: &str) -> Error {
    #[derive(Deserialize)]
    struct Envelope {
        error: RpcStatus,
    }
    #[derive(Deserialize)]
    struct RpcStatus {
        #[serde(default)]
        status: String,
        #[serde(default)]
        message: String,
    }
    match serde_json::from_str::<Envelope>(body) {
        // status も message も無い本文は読めなかったものとして扱い、本文の先頭を残す
        Ok(envelope)
            if !(envelope.error.status.is_empty() && envelope.error.message.is_empty()) =>
        {
            Error::Rpc {
                http_status,
                status: envelope.error.status,
                message: envelope.error.message,
            }
        }
        _ => Error::Rpc {
            http_status,
            status: String::new(),
            message: body.chars().take(500).collect(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 未知の列挙値はotherで受けて元の文字列で書き出す() {
        let g: Granularity = serde_json::from_str("\"NEW_KIND\"").unwrap();
        assert_eq!(g, Granularity::Other("NEW_KIND".to_string()));
        assert_eq!(g.to_string(), "NEW_KIND");
        assert_eq!(g.precision_rank(), 0);
        assert_eq!(serde_json::to_value(&g).unwrap(), "NEW_KIND");
        for (wire, mode) in [("DRIVE", TravelMode::Drive), ("WALK", TravelMode::Walk)] {
            assert_eq!(
                serde_json::from_value::<TravelMode>(json!(wire)).unwrap(),
                mode
            );
            assert_eq!(mode.as_str(), wire);
        }
        assert_eq!(Granularity::default(), Granularity::Unspecified);
    }

    #[test]
    fn 同率なら先頭を選ぶ() {
        let json = r#"{"results":[
            {"placeId":"a","location":{"latitude":1,"longitude":2},"granularity":"APPROXIMATE"},
            {"placeId":"b","location":{"latitude":1,"longitude":2},"granularity":"GEOMETRIC_CENTER"},
            {"placeId":"c","location":{"latitude":1,"longitude":2},"granularity":"GEOMETRIC_CENTER"}
        ]}"#;
        let r: GeocodeAddressResponse = serde_json::from_str(json).unwrap();
        assert_eq!(most_precise(&r.results).unwrap().place_id, "b");
        assert!(most_precise(&[]).is_none());
    }

    #[test]
    fn 結果はserializeで同じ形に戻る() {
        let json = r#"{"results":[{
            "place":"places/p1","placeId":"p1",
            "location":{"latitude":35.658,"longitude":139.6994},"granularity":"ROOFTOP",
            "viewport":{"low":{"latitude":35.65,"longitude":139.69},"high":{"latitude":35.66,"longitude":139.7}},
            "bounds":{"low":{"latitude":35.65,"longitude":139.69},"high":{"latitude":35.66,"longitude":139.7}},
            "formattedAddress":"日本、〒150-0002 東京都渋谷区渋谷２丁目２４−１２",
            "postalAddress":{"revision":0,"regionCode":"JP","languageCode":"ja","postalCode":"150-0002",
                "sortingCode":"s","administrativeArea":"東京都","locality":"渋谷区","sublocality":"渋谷",
                "addressLines":["渋谷２丁目２４−１２"],"recipients":["r"],"organization":"o"},
            "addressComponents":[{"longText":"東京都","shortText":"東京都","types":["administrative_area_level_1"],"languageCode":"ja"}],
            "postalCodeLocalities":[{"text":"渋谷区","languageCode":"ja"}],
            "types":["premise"],
            "plusCode":{"globalCode":"8Q7XMPM2+6Q","compoundCode":"MPM2+6Q 渋谷区"}
        },{"location":{"latitude":1,"longitude":2},"granularity":"NEW_KIND"}]}"#;
        let parsed: GeocodeAddressResponse = serde_json::from_str(json).unwrap();
        let again: GeocodeAddressResponse =
            serde_json::from_str(&serde_json::to_string(&parsed).unwrap()).unwrap();
        assert_eq!(parsed, again);
        // 書き出しは Google と同じ camelCase・同じ精度の文字列
        let written = serde_json::to_value(&parsed.results[0]).unwrap();
        assert_eq!(written["placeId"], "p1");
        assert_eq!(written["granularity"], "ROOFTOP");
        assert_eq!(written["postalAddress"]["administrativeArea"], "東京都");
        assert_eq!(
            serde_json::to_value(&parsed.results[1]).unwrap()["granularity"],
            "NEW_KIND"
        );
    }

    #[test]
    fn 行き先の本文は問い合わせの種類ごとに組み立てる() {
        let body = destinations_body(
            &DestinationsRequest::place("places/p1")
                .language_code("ja")
                .travel_mode(TravelMode::Walk),
        )
        .unwrap();
        assert_eq!(
            body,
            json!({"place": "places/p1", "languageCode": "ja", "travelModes": ["WALK"]})
        );
        let body = destinations_body(&DestinationsRequest::address("東京都渋谷区")).unwrap();
        assert_eq!(
            body,
            json!({"addressQuery": {"addressQuery": "東京都渋谷区"}})
        );
        let postal = PostalAddress {
            region_code: "JP".into(),
            locality: Some("渋谷区".into()),
            ..Default::default()
        };
        let body = destinations_body(&DestinationsRequest::postal(&postal)).unwrap();
        // 値の無い項目（null・空文字・空の配列・revision 0）は送らない
        assert_eq!(
            body,
            json!({"addressQuery": {"address": {"regionCode": "JP", "locality": "渋谷区"}}})
        );
        let full = PostalAddress {
            revision: 1,
            region_code: "JP".into(),
            language_code: Some("ja".into()),
            postal_code: Some("150-0002".into()),
            sorting_code: Some("s".into()),
            administrative_area: Some("東京都".into()),
            locality: Some("渋谷区".into()),
            sublocality: Some("渋谷".into()),
            address_lines: vec!["2-24-12".into(), "".into()],
            recipients: vec!["r".into()],
            organization: Some("o".into()),
        };
        assert_eq!(
            postal_json(&full),
            json!({"revision": 1, "regionCode": "JP", "languageCode": "ja", "postalCode": "150-0002",
                   "sortingCode": "s", "administrativeArea": "東京都", "locality": "渋谷区",
                   "sublocality": "渋谷", "organization": "o", "addressLines": ["2-24-12"], "recipients": ["r"]})
        );
        let body = destinations_body(&DestinationsRequest::location(35.6, 139.7).place_filter(
            PlaceFilter {
                structure_type: Some(StructureType::Building),
                addressability: Some(Addressability::Primary),
            },
        ))
        .unwrap();
        assert_eq!(
            body,
            json!({"locationQuery": {
                "location": {"latitude": 35.6, "longitude": 139.7},
                "placeFilter": {"structureType": "BUILDING", "addressability": "PRIMARY"}
            }})
        );
        let body = destinations_body(
            &DestinationsRequest::location(35.6, 139.7).place_filter(PlaceFilter::default()),
        )
        .unwrap();
        assert_eq!(body["locationQuery"]["placeFilter"], json!({}));
    }

    #[test]
    fn 行き先の本文は空の問い合わせと場違いな絞り込みを止める() {
        let only_region = PostalAddress {
            region_code: "JP".into(),
            address_lines: vec![" ".into()],
            ..Default::default()
        };
        for request in [
            DestinationsRequest::postal(&only_region),
            DestinationsRequest::location(f64::NAN, 139.7),
            DestinationsRequest::location(35.6, f64::INFINITY),
            DestinationsRequest::place(""),
            DestinationsRequest::place("places/"),
            DestinationsRequest::address("  "),
            DestinationsRequest::address("x").place_filter(PlaceFilter::default()),
        ] {
            assert!(
                matches!(destinations_body(&request), Err(Error::BuildRequest(_))),
                "{request:?}"
            );
        }
    }

    #[test]
    fn debugに資格情報を出さない() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "authorization",
            HeaderValue::from_static("Bearer secret-token"),
        );
        let printed = format!(
            "{:?} {:?}",
            Auth::ApiKey("secret-key".into()),
            Auth::Headers(headers)
        );
        assert!(!printed.contains("secret"), "{printed}");
        assert!(printed.contains("authorization"));
    }

    #[test]
    fn rpcエラーを読む() {
        let body = r#"{"error":{"code":403,"message":"Caller does not have required permission","status":"PERMISSION_DENIED"}}"#;
        match rpc_error(403, body) {
            Error::Rpc {
                http_status,
                status,
                message,
            } => {
                assert_eq!((http_status, status.as_str()), (403, "PERMISSION_DENIED"));
                assert!(message.contains("permission"));
            }
            other => panic!("{other:?}"),
        }
        match rpc_error(502, "<html>bad gateway</html>") {
            Error::Rpc {
                status, message, ..
            } => {
                assert!(status.is_empty());
                assert_eq!(message, "<html>bad gateway</html>");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn 住所の空と座標の非有限を見分ける() {
        assert!(postal_is_empty(&PostalAddress::default()));
        assert!(!postal_is_empty(&PostalAddress {
            postal_code: Some("150-0002".into()),
            ..Default::default()
        }));
        assert!(finite(LatLng {
            latitude: 35.6,
            longitude: 139.7
        })
        .is_ok());
        for (latitude, longitude) in [(f64::NAN, 0.0), (0.0, f64::NEG_INFINITY)] {
            assert!(matches!(
                finite(LatLng {
                    latitude,
                    longitude
                }),
                Err(Error::BuildRequest(_))
            ));
        }
    }
}
