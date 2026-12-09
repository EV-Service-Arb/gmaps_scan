#![doc = include_str!("../README.md")]

#[cfg(test)]
mod conformance;
mod dataforseo;

use std::fmt;

use gmaps_scan_core::keywords::{Ask, Keyword};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What answers keyword data, as its host configured it.
pub struct Keywords(Source);

enum Source {
	DataForSeo(dataforseo::Account),
}

impl Keywords {
	pub async fn answer(&self, ask: &Ask) -> Result<Vec<Keyword>, Refused> {
		match &self.0 {
			Source::DataForSeo(a) => a.answer(ask).await,
		}
	}
}

/// What answers keyword data: named here, and nowhere else.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Config {
	/// Its Google Ads tasks, on this account.
	#[serde(rename = "dataforseo")]
	DataForSeo(DataForSeo),
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DataForSeo {
	pub login: String,
	pub password: String,
	/// `https://api.dataforseo.com`, or its sandbox `https://sandbox.dataforseo.com` (made-up answers, nothing billed).
	pub origin: String,
}

/// Why an ask was not answered: nothing is billed for it and nothing is to be kept.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refused {
	/// This ask alone: asked again on a resume.
	Ask(String),
	/// Nothing more is asked until a person fixes it.
	Run(String),
}
impl fmt::Display for Refused {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Self::Ask(why) | Self::Run(why) => f.write_str(why),
		}
	}
}
impl std::error::Error for Refused {}

impl TryFrom<Config> for Keywords {
	type Error = eyre::Report;

	fn try_from(c: Config) -> eyre::Result<Self> {
		Ok(Self(match c {
			Config::DataForSeo(a) => Source::DataForSeo(dataforseo::Account::try_from(a)?),
		}))
	}
}

/// Keyword data a host held under a request it was once keyed by, re-expressed as the ask it answers and its
/// neutral form; none for a request no keyword data was ever kept under; an error for an answer that is a refusal.
// shortcut: exists for the hosts' caches' migrations, out once no cache holds such a row
pub fn rekeyed(url: &str, body: &str, answer: &serde_json::Value) -> eyre::Result<Option<(Ask, serde_json::Value)>> {
	dataforseo::rekeyed(url, body, answer)
}
