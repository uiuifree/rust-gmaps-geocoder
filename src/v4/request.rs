//! Request builders for Geocoding API v4. All borrow their inputs; build one per call.
use super::model::{Granularity, LatLng, PlaceFilter, PostalAddress, TravelMode, Viewport};

/// An address lookup ([`Client::geocode_address`](super::Client::geocode_address)):
/// `GET /v4/geocode/address/{addressQuery}` for a one-line address, or
/// `GET /v4/geocode/address?address.…` for a [`PostalAddress`].
#[derive(Debug, Clone, PartialEq)]
pub struct AddressRequest<'a> {
    pub(super) query: AddressQuery<'a>,
    pub(super) language_code: Option<&'a str>,
    pub(super) region_code: Option<&'a str>,
    pub(super) location_bias: Option<Viewport>,
}

/// 住所の渡し方(1行の文字列か、郵便の形式か)。
#[derive(Debug, Clone, PartialEq)]
pub(super) enum AddressQuery<'a> {
    Text(&'a str),
    Postal(&'a PostalAddress),
}

impl<'a> AddressRequest<'a> {
    /// A one-line address (Plus Codes allowed), with no language or region set.
    pub fn new(address: &'a str) -> Self {
        Self::with_query(AddressQuery::Text(address))
    }

    /// A one-line address with Japanese defaults: `languageCode=ja`, `regionCode=jp`.
    ///
    /// `regionCode` biases results toward Japan; unlike the classic endpoint's
    /// `components=country:JP`, v4 has no hard country filter.
    pub fn japan(address: &'a str) -> Self {
        Self::new(address).language_code("ja").region_code("jp")
    }

    /// A structured address. Empty fields are left out of the request.
    pub fn postal(address: &'a PostalAddress) -> Self {
        Self::with_query(AddressQuery::Postal(address))
    }

    fn with_query(query: AddressQuery<'a>) -> Self {
        Self {
            query,
            language_code: None,
            region_code: None,
            location_bias: None,
        }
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

    /// `locationBias.rectangle`: prefer results inside this rectangle (at most 180 degrees
    /// wide). A bias, not a filter.
    pub fn location_bias(mut self, rectangle: Viewport) -> Self {
        self.location_bias = Some(rectangle);
        self
    }
}

/// A coordinates → address lookup
/// ([`Client::geocode_location`](super::Client::geocode_location)):
/// `GET /v4/geocode/location?location.latitude=…&location.longitude=…`.
#[derive(Debug, Clone, PartialEq)]
pub struct LocationRequest<'a> {
    pub(super) location: LatLng,
    pub(super) language_code: Option<&'a str>,
    pub(super) region_code: Option<&'a str>,
    pub(super) types: Vec<&'a str>,
    pub(super) granularities: Vec<Granularity>,
}

impl<'a> LocationRequest<'a> {
    /// Look up these coordinates.
    pub fn new(latitude: f64, longitude: f64) -> Self {
        Self {
            location: LatLng {
                latitude,
                longitude,
            },
            language_code: None,
            region_code: None,
            types: Vec::new(),
            granularities: Vec::new(),
        }
    }

    /// `languageCode`: the language results are returned in.
    pub fn language_code(mut self, code: &'a str) -> Self {
        self.language_code = Some(code);
        self
    }

    /// `regionCode`: the region used to format the results.
    pub fn region_code(mut self, code: &'a str) -> Self {
        self.region_code = Some(code);
        self
    }

    /// `types`: keep only results of this place type (`locality`, `street_address`, …).
    /// Call repeatedly to allow several.
    pub fn result_type(mut self, place_type: &'a str) -> Self {
        self.types.push(place_type);
        self
    }

    /// `granularity`: keep only results of this granularity. Call repeatedly to allow
    /// several.
    pub fn granularity(mut self, granularity: Granularity) -> Self {
        self.granularities.push(granularity);
        self
    }
}

/// A Place ID lookup ([`Client::geocode_place`](super::Client::geocode_place)):
/// `GET /v4/geocode/places/{placeId}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceRequest<'a> {
    pub(super) place_id: &'a str,
    pub(super) language_code: Option<&'a str>,
    pub(super) region_code: Option<&'a str>,
}

impl<'a> PlaceRequest<'a> {
    /// Look up a place by ID. Both `ChIJ…` and the resource name `places/ChIJ…` are accepted.
    pub fn new(place_id: &'a str) -> Self {
        Self {
            place_id: place_id.strip_prefix("places/").unwrap_or(place_id),
            language_code: None,
            region_code: None,
        }
    }

    /// `languageCode`: the language the result is returned in.
    pub fn language_code(mut self, code: &'a str) -> Self {
        self.language_code = Some(code);
        self
    }

    /// `regionCode`: the region used to format the result.
    pub fn region_code(mut self, code: &'a str) -> Self {
        self.region_code = Some(code);
        self
    }
}

/// A destinations search
/// ([`Client::search_destinations`](super::Client::search_destinations)):
/// `POST /v4/geocode/destinations`.
///
/// The method has no default response fields, so a field mask is always sent: `*` (every
/// field) unless you set [`field_mask`](Self::field_mask).
#[derive(Debug, Clone, PartialEq)]
pub struct DestinationsRequest<'a> {
    pub(super) query: DestinationQuery<'a>,
    pub(super) language_code: Option<&'a str>,
    pub(super) region_code: Option<&'a str>,
    pub(super) travel_modes: Vec<TravelMode>,
    pub(super) place_filter: Option<PlaceFilter>,
    pub(super) field_mask: &'a str,
}

/// 行き先の探し方(どれか1つ)。
#[derive(Debug, Clone, PartialEq)]
pub(super) enum DestinationQuery<'a> {
    Place(&'a str),
    Address(&'a str),
    Postal(&'a PostalAddress),
    Location(LatLng),
}

impl<'a> DestinationsRequest<'a> {
    /// Destinations of a place. Both `ChIJ…` and `places/ChIJ…` are accepted.
    pub fn place(place_id: &'a str) -> Self {
        Self::with_query(DestinationQuery::Place(
            place_id.strip_prefix("places/").unwrap_or(place_id),
        ))
    }

    /// Destinations of a one-line address.
    pub fn address(address: &'a str) -> Self {
        Self::with_query(DestinationQuery::Address(address))
    }

    /// Destinations of a structured address.
    pub fn postal(address: &'a PostalAddress) -> Self {
        Self::with_query(DestinationQuery::Postal(address))
    }

    /// Destinations at these coordinates (narrow them with
    /// [`place_filter`](Self::place_filter)).
    pub fn location(latitude: f64, longitude: f64) -> Self {
        Self::with_query(DestinationQuery::Location(LatLng {
            latitude,
            longitude,
        }))
    }

    fn with_query(query: DestinationQuery<'a>) -> Self {
        Self {
            query,
            language_code: None,
            region_code: None,
            travel_modes: Vec::new(),
            place_filter: None,
            field_mask: "*",
        }
    }

    /// `languageCode`: the language results are returned in.
    pub fn language_code(mut self, code: &'a str) -> Self {
        self.language_code = Some(code);
        self
    }

    /// `regionCode`: the region used to format the results.
    pub fn region_code(mut self, code: &'a str) -> Self {
        self.region_code = Some(code);
        self
    }

    /// `travelModes`: keep only navigation points for this mode. Call repeatedly to allow
    /// several; none means every mode.
    pub fn travel_mode(mut self, mode: TravelMode) -> Self {
        self.travel_modes.push(mode);
        self
    }

    /// `locationQuery.placeFilter`: only for [`location`](Self::location) queries — any
    /// other query fails with [`Error::BuildRequest`](crate::Error::BuildRequest).
    pub fn place_filter(mut self, filter: PlaceFilter) -> Self {
        self.place_filter = Some(filter);
        self
    }

    /// The response field mask sent as `X-Goog-FieldMask` (default `*`, every field), e.g.
    /// `destinations.primary,destinations.entrances`.
    pub fn field_mask(mut self, mask: &'a str) -> Self {
        self.field_mask = mask;
        self
    }
}
