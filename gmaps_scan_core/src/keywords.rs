//! Keyword data: keywords Google Ads relates to some, and how often each is searched a month, where a
//! point is. Who answers is the host's choice, made where it attaches `gmaps_scan_keywords`: an answer is
//! keyed by its [`Ask`] and held as [`Keyword`]s, whoever gave it.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Invalid, LatLng, definition::ensure};

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize, strum::IntoStaticStr)]
#[serde(tag = "ask", rename_all = "snake_case", deny_unknown_fields)]
#[strum(serialize_all = "snake_case")]
#[schemars(rename = "KeywordsAsk")]
pub enum Ask {
	/// Keywords related to these, each with its volume.
	Ideas(Terms),
	/// These keywords' volumes.
	Volumes(Terms),
}

/// Keywords searched where `at` is, in `language`: trimmed, lowercased, sorted and each once, so the same
/// question is the same ask.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Terms {
	pub keywords: Vec<String>,
	/// Google Ads answers for the country it is in.
	pub at: LatLng,
	/// ISO 639-1.
	pub language: String,
}
impl Terms {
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

/// A keyword and how often it is searched a month; none where Google Ads gives none.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Keyword {
	pub keyword: String,
	pub volume: Option<u64>,
	/// Advertisers' competition for it, 0–100.
	pub competition: Option<u8>,
}
