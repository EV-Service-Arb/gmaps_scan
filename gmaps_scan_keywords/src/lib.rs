#![doc = include_str!("../README.md")]

#[cfg(test)]
mod conformance;
mod dataforseo;

use gmaps_scan_core::{
	ask::Refused,
	keywords::{Ask, Keyword},
};
use gmaps_scan_dataforseo::DataForSeo;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What answers keyword data, as its host configured it.
pub struct Keywords(Source);
impl Keywords {
	pub async fn answer(&self, ask: &Ask) -> Result<Vec<Keyword>, Refused> {
		match &self.0 {
			Source::DataForSeo(a) => dataforseo::answer(a, ask).await,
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

enum Source {
	DataForSeo(gmaps_scan_dataforseo::Account),
}

impl TryFrom<Config> for Keywords {
	type Error = eyre::Report;

	fn try_from(c: Config) -> eyre::Result<Self> {
		Ok(Self(match c {
			Config::DataForSeo(a) => Source::DataForSeo(gmaps_scan_dataforseo::Account::try_from(a)?),
		}))
	}
}
