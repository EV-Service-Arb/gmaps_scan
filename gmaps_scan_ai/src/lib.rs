#![doc = include_str!("../README.md")]

#[cfg(test)]
mod conformance;
mod dataforseo;

pub use dataforseo::MAX_OUTPUT_TOKENS;
use gmaps_scan_core::{
	ai::{Ask, Said},
	ask::Refused,
};
use gmaps_scan_dataforseo::DataForSeo;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What answers AI engines' answers, as its host configured it.
pub struct Answers(Source);
impl Answers {
	pub async fn answer(&self, ask: &Ask) -> Result<Said, Refused> {
		assert_eq!(ask.engine.at_point(), ask.at.is_some(), "an ask carries a point exactly where its engine takes one");
		match &self.0 {
			Source::DataForSeo(a) => dataforseo::answer(a, ask).await,
		}
	}
}

/// What answers AI engines' answers: named here, and nowhere else.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Config {
	/// Its AI optimization and SERP tasks, on this account.
	#[serde(rename = "dataforseo")]
	DataForSeo(DataForSeo),
}

enum Source {
	DataForSeo(gmaps_scan_dataforseo::Account),
}

impl TryFrom<Config> for Answers {
	type Error = eyre::Report;

	fn try_from(c: Config) -> eyre::Result<Self> {
		Ok(Self(match c {
			Config::DataForSeo(a) => Source::DataForSeo(gmaps_scan_dataforseo::Account::try_from(a)?),
		}))
	}
}
