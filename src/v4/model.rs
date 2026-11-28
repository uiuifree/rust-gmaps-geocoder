//! Response types of Geocoding API v4 (also used to build some requests).
use serde::{Deserialize, Serialize};

/// Google が文字列で返す列挙。知らない値は `Other` で受け、書き出しは元の文字列に戻す。
macro_rules! wire_enum {
    (
        $(#[$meta:meta])*
        $name:ident {
            $( $(#[$vmeta:meta])* $variant:ident => $wire:literal, )+
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub enum $name {
            $( $(#[$vmeta])* $variant, )+
            /// A value this crate does not know yet.
            Other(String),
        }

        impl $name {
            /// The wire string (as Google spells it).
            pub fn as_str(&self) -> &str {
                match self {
                    $( $name::$variant => $wire, )+
                    $name::Other(s) => s,
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let s = String::deserialize(deserializer)?;
                Ok(match s.as_str() {
                    $( $wire => $name::$variant, )+
                    _ => $name::Other(s),
                })
            }
        }
    };
}

/// The response of an address lookup ([`Client::geocode_address`](super::Client::geocode_address)).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeocodeAddressResponse {
    /// The results, most relevant first. Absent (empty) when nothing matched.
    #[serde(default)]
    pub results: Vec<GeocodeResult>,
}

/// The response of a coordinates lookup ([`Client::geocode_location`](super::Client::geocode_location)).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeocodeLocationResponse {
    /// The results, most specific first. Absent (empty) when nothing matched.
    #[serde(default)]
    pub results: Vec<GeocodeResult>,
    /// The Plus Code of the coordinates in the request.
    pub plus_code: Option<PlusCode>,
}

/// One v4 geocoding result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeocodeResult {
    /// Resource name of the place (`places/{placeId}`).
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
        first_component(&self.address_components, component_type)
    }
}

/// 種類が一致する最初の住所要素の long_text。
fn first_component<'a>(
    components: &'a [AddressComponent],
    component_type: &str,
) -> Option<&'a str> {
    components
        .iter()
        .find(|c| c.types.iter().any(|t| t == component_type))
        .map(|c| c.long_text.as_str())
}

/// WGS 84 coordinates.
///
/// Zero values may be omitted on the wire, so both fields default to `0.0`.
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
///
/// Returned in results, and accepted as a structured query by
/// [`AddressRequest::postal`](super::AddressRequest::postal) and
/// [`DestinationsRequest::postal`](super::DestinationsRequest::postal); build one with
/// `..Default::default()` for the fields you leave out.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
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

wire_enum! {
    /// How precise a result's location is (v4's counterpart of the classic `location_type`).
    Granularity {
        /// The location of an actual plot of land.
        Rooftop => "ROOFTOP",
        /// Interpolated between numbered points on a street.
        RangeInterpolated => "RANGE_INTERPOLATED",
        /// The centre of a polygon (a building, a park, a district).
        GeometricCenter => "GEOMETRIC_CENTER",
        /// Anything coarser.
        Approximate => "APPROXIMATE",
        /// `GRANULARITY_UNSPECIFIED` or absent.
        Unspecified => "GRANULARITY_UNSPECIFIED",
    }
}

/// 項目が無いときは GRANULARITY_UNSPECIFIED と同じ扱い。
impl Default for Granularity {
    fn default() -> Self {
        Granularity::Unspecified
    }
}

impl Granularity {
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

/// The most precise result by [`Granularity::precision_rank`]; ties keep Google's order.
pub fn most_precise(results: &[GeocodeResult]) -> Option<&GeocodeResult> {
    results
        .iter()
        .enumerate()
        .max_by_key(|(index, r)| (r.granularity.precision_rank(), std::cmp::Reverse(*index)))
        .map(|(_, r)| r)
}

/// The response of [`Client::search_destinations`](super::Client::search_destinations).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchDestinationsResponse {
    /// One destination when the query is unambiguous, otherwise several or none.
    #[serde(default)]
    pub destinations: Vec<Destination>,
}

/// A destination: the place itself plus what helps you arrive there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    /// The primary place of the destination.
    pub primary: Option<PlaceView>,
    /// Larger places that contain the primary place (a building containing a shop).
    #[serde(default)]
    pub containing_places: Vec<PlaceView>,
    /// Smaller places inside the primary place (units of a building).
    #[serde(default)]
    pub sub_destinations: Vec<PlaceView>,
    /// Landmarks that help describe where the destination is.
    #[serde(default)]
    pub landmarks: Vec<Landmark>,
    /// Entrances of the destination.
    #[serde(default)]
    pub entrances: Vec<Entrance>,
    /// Points to navigate to (drop-off, pick-up, parking).
    #[serde(default)]
    pub navigation_points: Vec<NavigationPoint>,
}

/// A place as seen by the destinations search.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceView {
    /// Resource name of the place (`places/{placeId}`).
    #[serde(default)]
    pub place: String,
    /// The place ID.
    #[serde(default)]
    pub place_id: String,
    /// Human-readable name.
    pub display_name: Option<LocalizedText>,
    /// The primary place type.
    pub primary_type: Option<String>,
    /// Place types.
    #[serde(default)]
    pub types: Vec<String>,
    /// One-line formatted address.
    pub formatted_address: Option<String>,
    /// The address in postal format.
    pub postal_address: Option<PostalAddress>,
    /// What kind of structure the place is.
    pub structure_type: Option<StructureType>,
    /// The coordinates.
    pub location: Option<LatLng>,
    /// The outline as a GeoJSON geometry (kept as raw JSON).
    pub display_polygon: Option<serde_json::Value>,
    /// Structured address components.
    #[serde(default)]
    pub address_components: Vec<AddressComponent>,
}

impl PlaceView {
    /// The `long_text` of the first address component carrying `component_type`.
    pub fn component(&self, component_type: &str) -> Option<&str> {
        first_component(&self.address_components, component_type)
    }
}

wire_enum! {
    /// What kind of structure a [`PlaceView`] is.
    StructureType {
        /// `STRUCTURE_TYPE_UNSPECIFIED`.
        Unspecified => "STRUCTURE_TYPE_UNSPECIFIED",
        /// A point location.
        Point => "POINT",
        /// A section of a building.
        Section => "SECTION",
        /// A building.
        Building => "BUILDING",
        /// Grounds that contain buildings (a campus, a park).
        Grounds => "GROUNDS",
    }
}

wire_enum! {
    /// Which places a location query may return ([`PlaceFilter::addressability`]).
    Addressability {
        /// `ADDRESSABILITY_UNSPECIFIED`.
        Unspecified => "ADDRESSABILITY_UNSPECIFIED",
        /// Any place.
        Any => "ANY",
        /// Places whose address is their primary identity.
        Primary => "PRIMARY",
        /// Places that have an address, even if weakly associated.
        Weak => "WEAK",
    }
}

/// A landmark near a destination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Landmark {
    /// How the destination relates to the landmark ("near …").
    pub relational_description: Option<LocalizedText>,
    /// What the landmark is useful for.
    #[serde(default)]
    pub tags: Vec<LandmarkTag>,
    /// Straight-line distance to the destination, in metres.
    pub straight_line_distance_meters: Option<f64>,
    /// Travel distance to the destination along the road network, in metres.
    pub travel_distance_meters: Option<f64>,
    /// The landmark place.
    pub place: Option<PlaceView>,
}

wire_enum! {
    /// A [`Landmark`] tag.
    LandmarkTag {
        /// `TAG_UNSPECIFIED`.
        Unspecified => "TAG_UNSPECIFIED",
        /// Useful to describe the address.
        Address => "ADDRESS",
        /// Useful to find the way on arrival.
        Arrival => "ARRIVAL",
    }
}

/// An entrance of a destination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entrance {
    /// Human-readable name.
    pub display_name: Option<LocalizedText>,
    /// The coordinates.
    pub location: Option<LatLng>,
    /// Entrance tags.
    #[serde(default)]
    pub tags: Vec<EntranceTag>,
    /// The place the entrance belongs to (`places/{placeId}`).
    pub place: Option<String>,
}

wire_enum! {
    /// An [`Entrance`] tag.
    EntranceTag {
        /// `TAG_UNSPECIFIED`.
        Unspecified => "TAG_UNSPECIFIED",
        /// The preferred entrance.
        Preferred => "PREFERRED",
    }
}

/// A point to navigate to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NavigationPoint {
    /// Opaque token identifying the point.
    pub navigation_point_token: Option<String>,
    /// Human-readable name.
    pub display_name: Option<LocalizedText>,
    /// The coordinates.
    pub location: Option<LatLng>,
    /// Travel modes the point is suited for.
    #[serde(default)]
    pub travel_modes: Vec<TravelMode>,
    /// What the point is used for.
    #[serde(default)]
    pub usages: Vec<NavigationPointUsage>,
}

wire_enum! {
    /// A travel mode ([`NavigationPoint::travel_modes`],
    /// [`DestinationsRequest::travel_mode`](super::DestinationsRequest::travel_mode)).
    TravelMode {
        /// `TRAVEL_MODE_UNSPECIFIED`.
        Unspecified => "TRAVEL_MODE_UNSPECIFIED",
        /// Driving.
        Drive => "DRIVE",
        /// Walking.
        Walk => "WALK",
    }
}

wire_enum! {
    /// What a [`NavigationPoint`] is used for.
    NavigationPointUsage {
        /// `USAGE_UNSPECIFIED`.
        Unspecified => "USAGE_UNSPECIFIED",
        /// Not known.
        Unknown => "UNKNOWN",
        /// Dropping off.
        Dropoff => "DROPOFF",
        /// Picking up.
        Pickup => "PICKUP",
        /// Parking.
        Parking => "PARKING",
    }
}

/// Filters places returned for a location query
/// ([`DestinationsRequest::place_filter`](super::DestinationsRequest::place_filter)).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlaceFilter {
    /// Only places of this structure type.
    pub structure_type: Option<StructureType>,
    /// Only places with this addressability.
    pub addressability: Option<Addressability>,
}
