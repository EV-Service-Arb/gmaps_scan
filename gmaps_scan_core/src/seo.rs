//! What Google shows that Places does not: the Maps pack at a point, and keywords' ideas and monthly
//! volumes. Who answers is the host's choice, made where it attaches `gmaps_scan_seo`, and never part of
//! what is asked: an answer is keyed by its [`Ask`] and held in the forms here, whoever gave it.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
	Invalid, LatLng,
	definition::ensure,
	scan::{Device, Place},
};

/// An SEO ask: everything its answer depends on, and nothing about who answers it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, strum::IntoStaticStr)]
#[serde(tag = "seo", rename_all = "snake_case", deny_unknown_fields)]
#[strum(serialize_all = "snake_case")]
#[schemars(rename = "SeoAsk")]
pub enum Ask {
	/// The places Maps lists for `term` centred on `at`: a [`Pack`].
	MapsPack {
		term: String,
		/// [lat, lon].
		at: [f64; 2],
		zoom: u8,
		device: Device,
		/// ISO 639-1, as the term is written.
		language: String,
		/// How far down the list is read.
		depth: u8,
	},
	/// Keywords Google Ads relates to these, each with its volume: [`Keyword`]s.
	KeywordIdeas(Keywords),
	/// These keywords' volumes: [`Keyword`]s.
	KeywordVolumes(Keywords),
}

/// Keywords searched where `at` is, in `language`: trimmed, lowercased, sorted and each once, so the same
/// question is the same ask.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Keywords {
	pub keywords: Vec<String>,
	/// Google Ads answers for the country it is in.
	pub at: LatLng,
	/// ISO 639-1.
	pub language: String,
}
impl Keywords {
	pub fn try_new(keywords: &[String], at: LatLng, language: &str) -> Result<Self, Invalid> {
		at.check()?;
		ensure(
			language.len() == 2 && language.bytes().all(|b| b.is_ascii_lowercase()),
			format!("{language:?} is not a language's two-letter code"),
		)?;
		let mut keywords: Vec<String> = keywords.iter().map(|k| k.trim().to_lowercase()).collect();
		keywords.sort();
		keywords.dedup();
		ensure(!keywords.is_empty() && keywords.iter().all(|k| !k.is_empty()), "no keyword, or an empty one".to_owned())?;
		Ok(Self {
			keywords,
			at,
			language: language.to_owned(),
		})
	}
}

/// A Maps pack: the organic places, ads left out, in Maps' order, each as the listing describes it. Its
/// ids are Places' where Maps gives one, else `cid:` and Google's CID.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pack {
	pub places: Vec<Place>,
}

/// A keyword and how often it is searched a month; none where Google Ads gives none.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Keyword {
	pub keyword: String,
	pub volume: Option<u64>,
	/// Advertisers' competition for it, 0–100.
	pub competition: Option<u8>,
}
