#![doc = include_str!("../README.md")]

#[cfg(test)]
mod conformance;
mod dataforseo;
mod places;

use std::fmt;

use gmaps_scan_core::{Ask, Key, Via};
pub use places::Spent;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Who answers a listing or a place, as its host configured them: each run names one.
pub struct Listings {
	places: Option<places::Places>,
	dataforseo: Option<dataforseo::Account>,
}
impl Listings {
	/// Who may answer here.
	pub fn vias(&self) -> Vec<Via> {
		[(Via::Places, self.places.is_some()), (Via::DataForSeo, self.dataforseo.is_some())]
			.into_iter()
			.filter_map(|(v, on)| on.then_some(v))
			.collect()
	}

	/// A listing or a place answered by `via`, in the form `gmaps_scan_core` gives it: a
	/// [`gmaps_scan_core::Listed`], a [`gmaps_scan_core::Place`]. `key`: the Places key a Places answer is
	/// billed on, a host's own choice of its keys.
	pub async fn answer(&self, ask: &Ask, via: Via, key: Option<&str>) -> Result<Bought, Refused> {
		most(ask, via)?;
		let (answer, units) = match (ask, via) {
			(Ask::Listing { listing, depth, fields, .. }, Via::Places) => {
				let (l, units) = self.places()?.listing(key.ok_or_else(keyless)?, listing, *depth, *fields).await?;
				(json(&l), units)
			}
			(Ask::Listing { listing, depth, .. }, Via::DataForSeo) => {
				let (l, units) = self.dataforseo()?.listing(listing, *depth).await?;
				(json(&l), units)
			}
			(Ask::Place { id, language, .. }, Via::Places) => (json(&self.places()?.place(key.ok_or_else(keyless)?, id, language).await?), 1),
			(Ask::Place { id, at, language }, Via::DataForSeo) => (json(&self.dataforseo()?.place(id, *at, language).await?), 1),
			(Ask::Pack(_) | Ask::Keywords(_), _) => unreachable!("a pack or keyword data is no listing's to answer"),
		};
		Ok(Bought { answer, units })
	}

	fn places(&self) -> Result<&places::Places, Refused> {
		self.places.as_ref().ok_or_else(|| Refused::Run("Google Places is not configured here".to_owned()))
	}

	fn dataforseo(&self) -> Result<&dataforseo::Account, Refused> {
		self.dataforseo.as_ref().ok_or_else(|| Refused::Run("DataForSEO is not configured here".to_owned()))
	}
}

/// An answer, and the units of whoever answered it that it spent: Places requests, DataForSEO tasks.
#[derive(Clone, Debug, PartialEq)]
pub struct Bought {
	pub answer: serde_json::Value,
	pub units: u32,
}

/// The most units `ask` can spend of `via`'s: what a quote is bounded by. A depth `via` cannot read is
/// refused here, before anything is asked.
pub fn most(ask: &Ask, via: Via) -> Result<u32, Refused> {
	match ask {
		Ask::Listing { depth, .. } => listing_most(*depth, via),
		Ask::Place { .. } => Ok(1),
		Ask::Pack(_) | Ask::Keywords(_) => unreachable!("a pack or keyword data is no listing's to answer"),
	}
}

/// [`most`] of a listing to `depth`, whatever it lists.
pub fn listing_most(depth: u8, via: Via) -> Result<u32, Refused> {
	Ok(match via {
		Via::Places => {
			let pages = depth.div_ceil(places::PAGE);
			if pages > places::PAGES {
				return Err(Refused::Run(format!(
					"Google Places lists no further than {} places, and {depth} are asked",
					places::PAGE * places::PAGES
				)));
			}
			u32::from(pages)
		}
		Via::DataForSeo => u32::from(depth.div_ceil(dataforseo::HUNDRED)),
	})
}

/// What `via` bills by, plural.
pub fn unit(via: Via) -> &'static str {
	match via {
		Via::Places => "Places requests",
		Via::DataForSeo => "DataForSEO tasks",
	}
}

/// Who may answer. Nothing is assumed: one unset answers nothing.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
	/// Google Places, on the key its host hands each ask.
	pub places: Option<Places>,
	/// DataForSEO's API account.
	pub dataforseo: Option<DataForSeo>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Places {
	/// `https://places.googleapis.com`, or a stand-in's.
	pub origin: String,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DataForSeo {
	pub login: String,
	pub password: String,
	/// `https://api.dataforseo.com`, or its sandbox `https://sandbox.dataforseo.com` (made-up answers, nothing billed).
	pub origin: String,
}

/// Why an ask was not answered: nothing is billed for it and nothing is to be kept. Its sentence is what a
/// person is told; what the provider said is on the terminal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refused {
	/// This ask alone: asked again on a resume.
	Ask(String),
	/// Nothing more is asked until a person fixes it.
	Run(String),
	/// The Places key it was asked on is spent for a window: a host with others asks on the next.
	Key(Spent),
}
impl fmt::Display for Refused {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Self::Ask(why) | Self::Run(why) => f.write_str(why),
			Self::Key(spent) => write!(f, "{spent}"),
		}
	}
}
impl std::error::Error for Refused {}

impl TryFrom<Config> for Listings {
	type Error = eyre::Report;

	fn try_from(c: Config) -> eyre::Result<Self> {
		Ok(Self {
			places: c.places.map(places::Places::try_from).transpose()?,
			dataforseo: c.dataforseo.map(dataforseo::Account::try_from).transpose()?,
		})
	}
}

/// A place's details a host held under the URL it was once asked at, re-expressed as the place it
/// describes; an error for any other request, or an answer that is a refusal.
// shortcut: exists for the hosts' caches' one migration, out once no cache holds such a row
pub fn rekeyed_place(url: &str, answer: &serde_json::Value) -> eyre::Result<(Key, serde_json::Value)> {
	places::rekeyed_place(url, answer)
}

/// A legacy Places text search: its first page's body, and the answers to it and each page chained after it
/// by token, in order, as the listing it answers asked in `language` — the one place a key states a language
/// that was not sent, Places having answered in the region's.
// shortcut: exists for the hosts' caches' one migration, out once no cache holds such a row
pub fn rekeyed_listing(body: &str, pages: &[&serde_json::Value], language: &str) -> eyre::Result<(Key, serde_json::Value)> {
	places::rekeyed_listing(body, pages, language)
}

fn keyless() -> Refused {
	Refused::Run("Google Places is asked on a key, and none is set here".to_owned())
}

fn json(answer: impl Serialize) -> serde_json::Value {
	serde_json::to_value(answer).expect("an answer serialises")
}
