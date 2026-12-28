//! What a host buys, and the forms it is answered in whoever answers: a [`Via`] its host chooses per run,
//! which nothing here can tell apart. A host holds an answer under its ask's [`Key`].
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Node, ai, grid::Bbox, keywords, pack::PackAt};

/// A depth is read in these: a listing's page, and the step of Maps' own list.
pub const DEPTH_STEP: u8 = 20;
/// Of a listing's depth, whoever reads it.
pub const MAX_DEPTH: u8 = 100;

/// A billed ask: what is asked, how far and how fully a listing is read, and where it is asked from.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
	/// Google's places for a term about an area, in its order: a [`Listed`].
	Listing {
		listing: Listing,
		/// Places down the list, in [`DEPTH_STEP`]s.
		depth: u8,
		fields: Fields,
		/// The lattice node it is asked from, kept beside the answer. None for a scan's point, which no
		/// lattice may snap to.
		node: Option<Node>,
	},
	/// A place, described: a [`Place`].
	Place {
		id: String,
		/// Where a listing named it, [lat, lon], and in what language: DataForSEO finds a profile only from
		/// both.
		at: [f64; 2],
		language: String,
	},
	/// The Maps pack at a point, of whoever the host attached.
	Pack(PackAt),
	/// Keyword data, of whoever the host attached.
	Keywords(keywords::Ask),
	/// An AI engine's answer, of whoever the host attached.
	Answer(ai::Ask),
}
impl Ask {
	/// What its answer is held under.
	pub fn key(&self) -> Key {
		match self {
			Self::Listing { listing, .. } => Key::Listing(listing.clone()),
			Self::Place { id, .. } => Key::Place { id: id.clone() },
			Self::Pack(a) => Key::Pack(a.clone()),
			Self::Keywords(a) => Key::Keywords(a.clone()),
			Self::Answer(a) => Key::Answer(a.clone()),
		}
	}

	pub fn node(&self) -> Option<Node> {
		match self {
			Self::Listing { node, .. } => *node,
			Self::Place { .. } | Self::Pack(_) | Self::Keywords(_) | Self::Answer(_) => None,
		}
	}
}

/// What an answer is held under: its ask, less how far and how fully a listing is read, where it is
/// asked from and where a place was seen. A held answer serves every ask it covers (`_sources`), and one
/// asked again is a version of it, the latest serving.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Key {
	Listing(Listing),
	Place { id: String },
	Pack(PackAt),
	Keywords(keywords::Ask),
	Answer(ai::Ask),
}

/// Google's list for a term about an area.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
	pub term: String,
	pub around: Around,
	/// ISO 639-1, as the term is written.
	pub language: String,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Around {
	/// Within it, and nothing outside: no searcher stands in it.
	Tile(Bbox),
	/// A searcher at `at` [lat, lon], the list reaching about `radius_m` and past it.
	Near { at: [f64; 2], radius_m: f64 },
}

/// How fully a listing names its places.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fields {
	Ids,
	Described,
}

/// A listing's answer.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Listed {
	/// In Google's order.
	pub places: Vec<Listee>,
	/// How far down the list it was read.
	pub depth: u8,
	/// Whoever answered says a place is behind the last one read. Never a count's: a tile's list read to
	/// its depth may hold fewer.
	pub more: bool,
}
impl Listed {
	/// The list is Google Maps' own and not the Places API's: [`Kind`] is in its describer's words, and only
	/// Maps' names a profile's category. One nobody carries a category in reads as the API's.
	pub fn by_maps(&self) -> bool {
		self.places.iter().any(|p| {
			matches!(
				p,
				Listee::Place(Place {
					kind: Some(Kind::Category { .. }),
					..
				})
			)
		})
	}
}

/// A place a listing names: by its id, or described where the answer describes it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Listee {
	Id(String),
	Place(Place),
}
impl Listee {
	pub fn id(&self) -> &str {
		match self {
			Self::Id(id) => id,
			Self::Place(p) => &p.id,
		}
	}
}

/// A place as whoever answered describes it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
	/// Places' id, which Maps shares; else `cid:` and Google's CID, which merges with nothing.
	pub id: String,
	pub name: String,
	/// [lat, lon].
	pub at: [f64; 2],
	pub address: Option<String>,
	pub rating: Option<f64>,
	pub reviews: u32,
	pub website: Option<String>,
	pub phone: Option<String>,
	/// None where the answer says nothing of it.
	pub status: Option<Status>,
	pub kind: Option<Kind>,
	#[serde(default)]
	pub profile: Profile,
}

/// What else an answer told of a place, which a fit may read and no map draws. Each none where it did not say.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
	/// Its kinds past [`Place::kind`], in the same vocabulary; empty: it has no other.
	pub also: Option<Vec<Kind>>,
	/// It was open when asked.
	pub open: Option<bool>,
	pub claimed: Option<bool>,
	pub photos: Option<u32>,
	/// Reviews of one star to five.
	pub stars: Option<[u32; 5]>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
	Operational,
	ClosedTemporarily,
	ClosedPermanently,
}

/// What a place is, in the vocabulary of whoever described it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Kind {
	/// A Places type (`plumber`), of which Table A has a few hundred.
	Type { id: String, label: Option<String> },
	/// A Business Profile category (`gcid:plumber`), what the profile itself names; its id where the answer
	/// gives it.
	Category { id: Option<String>, label: String },
}
impl Kind {
	pub fn id(&self) -> Option<&str> {
		match self {
			Self::Type { id, .. } => Some(id),
			Self::Category { id, .. } => id.as_deref(),
		}
	}

	pub fn label(&self) -> Option<&str> {
		match self {
			Self::Type { label, .. } => label.as_deref(),
			Self::Category { label, .. } => Some(label),
		}
	}
}

/// Why an ask was not answered: nothing is billed for it and nothing is to be kept. Never an answer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refused {
	/// This ask alone: asked again on a resume.
	Ask(String),
	/// Nothing more is asked until a person fixes it: an account, a balance, a wall, an answer that no longer reads.
	Run(String),
}
impl std::fmt::Display for Refused {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::Ask(why) | Self::Run(why) => f.write_str(why),
		}
	}
}
impl std::error::Error for Refused {}

/// Who answers a run's listings and places: a person's choice per run, of those its host configured.
/// Who answered is no part of a key; a listing's own words tell it ([`Listed::by_maps`]).
#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize, strum::EnumString, strum::IntoStaticStr, strum::VariantArray)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Via {
	Places,
	DataForSeo,
}

impl std::fmt::Display for Key {
	/// Its canonical text, which a host keys by.
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		let mut v = serde_json::to_value(self).expect("a key serialises");
		v.sort_all_objects(); // the key is this string, whatever order a consumer's serde_json keeps
		write!(f, "{v}")
	}
}
impl std::str::FromStr for Key {
	type Err = serde_json::Error;

	fn from_str(s: &str) -> Result<Self, Self::Err> {
		serde_json::from_str(s)
	}
}

impl std::fmt::Display for Via {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(match self {
			Self::Places => "Google Places",
			Self::DataForSeo => "DataForSEO",
		})
	}
}
