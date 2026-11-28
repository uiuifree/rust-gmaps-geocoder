//! Geocoding API **v4** (`geocode.googleapis.com/v4`): forward geocoding with an API key
//! *or* an OAuth 2.0 access token.
//!
//! The classic endpoint (`maps.googleapis.com/maps/api/geocode/json`, the rest of this
//! crate) accepts API keys only. v4 also accepts OAuth tokens, so a team can call it with
//! each member's own Google login — typically through Application Default Credentials and
//! service-account impersonation — instead of sharing a key.
//!
//! This module only builds and sends the HTTP request. **Getting a token is up to you**:
//! pass the headers your auth library produces (for example
//! `google_cloud_auth::credentials::Credentials::headers`, which already contains
//! `authorization` and, when a quota project is configured, `x-goog-user-project`) as
//! [`Auth::Headers`]. Tokens expire, so fetch fresh headers per request and let your auth
//! library cache them.
//!
//! ```no_run
//! # async fn run(headers: reqwest::header::HeaderMap) -> Result<(), uiuifree_gmaps_geocoder::Error> {
//! use uiuifree_gmaps_geocoder::v4::{AddressRequest, Auth, Client};
//!
//! let client = Client::new();
//! let results = client
//!     .geocode_address(&Auth::Headers(headers), &AddressRequest::japan("東京都渋谷区渋谷2-24-12"))
//!     .await?;
//! if let Some(best) = uiuifree_gmaps_geocoder::v4::most_precise(&results) {
//!     println!("{} {} {}", best.location.latitude, best.location.longitude, best.granularity);
//! }
//! # Ok(())
//! # }
//! ```
use crate::error::Error;
use reqwest::header::{HeaderMap, HeaderValue};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The v4 forward-geocoding endpoint; the address is appended as one path segment.
const DEFAULT_BASE_URL: &str = "https://geocode.googleapis.com/v4/geocode/address";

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

/// A forward-geocoding request (`GET /v4/geocode/address/{addressQuery}`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressRequest<'a> {
    address: &'a str,
    language_code: Option<&'a str>,
    region_code: Option<&'a str>,
}

impl<'a> AddressRequest<'a> {
    /// An unstructured address (Plus Codes allowed), with no language or region set.
    pub fn new(address: &'a str) -> Self {
        Self {
            address,
            language_code: None,
            region_code: None,
        }
    }

    /// Japanese defaults: `languageCode=ja`, `regionCode=jp`.
    ///
    /// `regionCode` biases results toward Japan; unlike the classic endpoint's
    /// `components=country:JP`, v4 has no hard country filter.
    pub fn japan(address: &'a str) -> Self {
        Self::new(address).language_code("ja").region_code("jp")
    }

    /// `languageCode`: the language results are returned in (BCP-47, e.g. `ja`).
    pub fn language_code(mut self, code: &'a str) -> Self {
        self.language_code = Some(code);
        self
    }

    /// `regionCode`: a two-letter CLDR region that biases (not restricts) results.
    pub fn region_code(mut self, code: &'a str) -> Self {
        self.region_code = Some(code);
        self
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

    /// Send requests somewhere other than Google (a mock server in tests). The address
    /// is appended to this URL as one percent-encoded path segment.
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
    /// [`Error::BuildRequest`] when the address is empty, the base URL cannot take a path
    /// segment or the API key is not a valid header value (nothing is sent). One attempt is made; use
    /// [`Error::is_retryable`].
    pub async fn geocode_address(
        &self,
        auth: &Auth,
        request: &AddressRequest<'_>,
    ) -> Result<Vec<GeocodeResult>, Error> {
        if request.address.trim().is_empty() {
            return Err(Error::BuildRequest("the address is empty".to_string()));
        }
        let mut url =
            reqwest::Url::parse(&self.base_url).map_err(|e| Error::BuildRequest(e.to_string()))?;
        url.path_segments_mut()
            .map_err(|()| Error::BuildRequest(self.base_url.clone()))?
            .pop_if_empty()
            .push(request.address);
        {
            let mut query = url.query_pairs_mut();
            if let Some(code) = request.language_code {
                query.append_pair("languageCode", code);
            }
            if let Some(code) = request.region_code {
                query.append_pair("regionCode", code);
            }
        }
        // 値が空のクエリは `?` だけ残るので消す
        if url.query() == Some("") {
            url.set_query(None);
        }
        let response = self
            .http
            .get(url)
            .headers(auth_headers(auth)?)
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(rpc_error(status.as_u16(), &body));
        }
        let parsed: GeocodeAddressResponse = response.json().await?;
        Ok(parsed.results)
    }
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

/// The response of `GET /v4/geocode/address/{addressQuery}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeocodeAddressResponse {
    /// The results, most relevant first. Absent (empty) when nothing matched.
    #[serde(default)]
    pub results: Vec<GeocodeResult>,
}

/// One v4 geocoding result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeocodeResult {
    /// Resource name of the place (`//places.googleapis.com/places/{placeId}`).
    #[serde(default)]
    pub place: String,
    /// The place ID.
    #[serde(default)]
    pub place_id: String,
    /// The coordinates.
    pub location: LatLng,
    /// How precise [`location`](Self::location) is.
    #[serde(default)]
    pub granularity: Granularity,
    /// A viewport suitable for displaying the result.
    pub viewport: Option<Viewport>,
    /// The bounding box of the address, when Google has one.
    pub bounds: Option<Viewport>,
    /// One-line formatted address.
    #[serde(default)]
    pub formatted_address: String,
    /// The address in postal format.
    pub postal_address: Option<PostalAddress>,
    /// Structured address components.
    #[serde(default)]
    pub address_components: Vec<AddressComponent>,
    /// Localities in the postal code (only for `postal_code` results).
    #[serde(default)]
    pub postal_code_localities: Vec<LocalizedText>,
    /// Place types (`street_address`, `premise`, `locality`, …).
    #[serde(default)]
    pub types: Vec<String>,
    /// The Plus Code of the location.
    pub plus_code: Option<PlusCode>,
}

impl GeocodeResult {
    /// The `long_text` of the first address component carrying `component_type`
    /// (`administrative_area_level_1`, `locality`, …).
    pub fn component(&self, component_type: &str) -> Option<&str> {
        self.address_components
            .iter()
            .find(|c| c.types.iter().any(|t| t == component_type))
            .map(|c| c.long_text.as_str())
    }
}

/// WGS 84 coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LatLng {
    /// Latitude in degrees.
    #[serde(default)]
    pub latitude: f64,
    /// Longitude in degrees.
    #[serde(default)]
    pub longitude: f64,
}

/// A rectangle given by its south-west (`low`) and north-east (`high`) corners.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Viewport {
    /// South-west corner.
    pub low: LatLng,
    /// North-east corner.
    pub high: LatLng,
}

/// An address component.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddressComponent {
    /// Full text (e.g. `東京都`).
    #[serde(default)]
    pub long_text: String,
    /// Abbreviated text.
    #[serde(default)]
    pub short_text: String,
    /// Component types.
    #[serde(default)]
    pub types: Vec<String>,
    /// CLDR language of this component.
    pub language_code: Option<String>,
}

/// Text with its language.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalizedText {
    /// The text.
    #[serde(default)]
    pub text: String,
    /// BCP-47 language of the text.
    pub language_code: Option<String>,
}

/// An address in postal format (`google.type.PostalAddress`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostalAddress {
    /// Schema revision (always 0).
    #[serde(default)]
    pub revision: i32,
    /// CLDR region code (`JP`).
    #[serde(default)]
    pub region_code: String,
    /// BCP-47 language of the address.
    pub language_code: Option<String>,
    /// Postal code.
    pub postal_code: Option<String>,
    /// Sorting code.
    pub sorting_code: Option<String>,
    /// Top-level administrative area (prefecture).
    pub administrative_area: Option<String>,
    /// City or town.
    pub locality: Option<String>,
    /// Sublocality.
    pub sublocality: Option<String>,
    /// Remaining address lines.
    #[serde(default)]
    pub address_lines: Vec<String>,
    /// Recipients.
    #[serde(default)]
    pub recipients: Vec<String>,
    /// Organization.
    pub organization: Option<String>,
}

/// A Plus Code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlusCode {
    /// Global code (`849VCWC8+R4`).
    #[serde(default)]
    pub global_code: String,
    /// Compound code (`CWC8+R4 Mountain View, CA, USA`).
    pub compound_code: Option<String>,
}

/// How precise a result's location is (v4's counterpart of the classic `location_type`).
///
/// Unknown values land in [`Granularity::Other`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum Granularity {
    /// The location of an actual plot of land.
    Rooftop,
    /// Interpolated between numbered points on a street.
    RangeInterpolated,
    /// The centre of a polygon (a building, a park, a district).
    GeometricCenter,
    /// Anything coarser.
    Approximate,
    /// `GRANULARITY_UNSPECIFIED` or absent.
    #[default]
    Unspecified,
    /// A value this crate does not know yet.
    Other(String),
}

impl Granularity {
    /// The wire string (`ROOFTOP`, …).
    pub fn as_str(&self) -> &str {
        match self {
            Granularity::Rooftop => "ROOFTOP",
            Granularity::RangeInterpolated => "RANGE_INTERPOLATED",
            Granularity::GeometricCenter => "GEOMETRIC_CENTER",
            Granularity::Approximate => "APPROXIMATE",
            Granularity::Unspecified => "GRANULARITY_UNSPECIFIED",
            Granularity::Other(s) => s,
        }
    }

    /// Higher is more precise: `ROOFTOP` 4, `RANGE_INTERPOLATED` 3, `GEOMETRIC_CENTER` 2,
    /// `APPROXIMATE` 1, anything else 0.
    pub fn precision_rank(&self) -> u8 {
        match self {
            Granularity::Rooftop => 4,
            Granularity::RangeInterpolated => 3,
            Granularity::GeometricCenter => 2,
            Granularity::Approximate => 1,
            Granularity::Unspecified | Granularity::Other(_) => 0,
        }
    }

    /// `ROOFTOP` or `RANGE_INTERPOLATED`.
    pub fn is_street_level(&self) -> bool {
        matches!(self, Granularity::Rooftop | Granularity::RangeInterpolated)
    }
}

impl std::fmt::Display for Granularity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for Granularity {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Granularity {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(match s.as_str() {
            "ROOFTOP" => Granularity::Rooftop,
            "RANGE_INTERPOLATED" => Granularity::RangeInterpolated,
            "GEOMETRIC_CENTER" => Granularity::GeometricCenter,
            "APPROXIMATE" => Granularity::Approximate,
            "GRANULARITY_UNSPECIFIED" => Granularity::Unspecified,
            _ => Granularity::Other(s),
        })
    }
}

/// The most precise result by [`Granularity::precision_rank`]; ties keep Google's order.
pub fn most_precise(results: &[GeocodeResult]) -> Option<&GeocodeResult> {
    results
        .iter()
        .enumerate()
        .max_by_key(|(index, r)| (r.granularity.precision_rank(), std::cmp::Reverse(*index)))
        .map(|(_, r)| r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 未知の精度はotherで受ける() {
        let g: Granularity = serde_json::from_str("\"NEW_KIND\"").unwrap();
        assert_eq!(g, Granularity::Other("NEW_KIND".to_string()));
        assert_eq!(g.to_string(), "NEW_KIND");
        assert_eq!(g.precision_rank(), 0);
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
    fn 空の応答は結果なし() {
        let r: GeocodeAddressResponse = serde_json::from_str("{}").unwrap();
        assert!(r.results.is_empty());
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
    fn 結果はserializeで同じ形に戻る() {
        let json = r#"{"results":[{
            "place":"//places.googleapis.com/places/p1","placeId":"p1",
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
}
