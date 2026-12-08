#![doc = include_str!("../README.md")]

mod browser;
#[cfg(test)]
mod conformance;
mod dataforseo;

use std::{fmt, path::PathBuf};

use gmaps_scan_core::seo;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where each kind of ask is answered from, as its host configured it.
pub struct Seo {
	maps_pack: Option<MapsPack>,
	dataforseo: Option<dataforseo::Account>,
}
impl Seo {
	/// `ask` answered, as `gmaps_scan_core::seo`'s form of it serialises: a [`seo::Pack`], or [`seo::Keyword`]s.
	pub async fn answer(&self, ask: &seo::Ask) -> Result<serde_json::Value, Refused> {
		match ask {
			seo::Ask::MapsPack { .. } => match &self.maps_pack {
				None => Err(Refused::Run("no Maps pack source is configured here".to_owned())),
				Some(MapsPack::DataForSeo) => json(self.dataforseo.as_ref().expect("checked when configured").pack(ask).await),
				Some(MapsPack::Browser(b)) => json(b.pack(ask).await),
			},
			seo::Ask::KeywordIdeas(k) => json(self.keywords()?.ideas(k).await),
			seo::Ask::KeywordVolumes(k) => json(self.keywords()?.volumes(k).await),
		}
	}

	fn keywords(&self) -> Result<&dataforseo::Account, Refused> {
		self.dataforseo.as_ref().ok_or_else(|| Refused::Run("no keyword data source is configured here".to_owned()))
	}
}

/// What answers what. Nothing is assumed: an unset source answers nothing, and the Maps pack names its
/// source.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
	/// Who answers the Maps pack; none: it is not answered.
	pub maps_pack: Option<Provider>,
	/// DataForSEO's API account: the Maps pack's when it answers it, and keywords' ideas and volumes.
	pub dataforseo: Option<DataForSeo>,
	/// A browser of this crate's own, when it answers the Maps pack.
	pub browser: Option<Browser>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
	DataForSeo,
	Browser,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DataForSeo {
	pub login: String,
	pub password: String,
	/// `https://api.dataforseo.com`, or its sandbox `https://sandbox.dataforseo.com` (made-up places, nothing billed).
	pub origin: String,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Browser {
	/// A Chromium the patchright driver drives (`chrome-headless-shell`).
	pub chromium: PathBuf,
	/// Where its profiles are kept, one per device: no one else's.
	pub profile: PathBuf,
	pub proxy: Proxy,
}

/// Where the browser's requests leave from.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Proxy {
	/// This host's own address.
	Direct,
	/// A proxy's URL, its credentials in it where it takes them.
	Via(String),
}

/// Why an ask was not answered: nothing is billed for it and nothing is to be kept.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refused {
	/// This ask alone: asked again on a resume.
	Ask(String),
	/// Nothing more is asked until a person fixes it.
	Run(String),
}

/// A held answer under the request it was once keyed by, re-expressed as the ask it answers and in its
/// neutral form; an error for any request this crate never keyed answers by, or an answer that is a refusal.
// shortcut: exists for the hosts' caches' one migration, out once no cache holds such a row
pub fn rekeyed(url: &str, body: &str, answer: &serde_json::Value) -> eyre::Result<(seo::Ask, serde_json::Value)> {
	dataforseo::rekeyed(url, body, answer)
}

enum MapsPack {
	DataForSeo,
	Browser(browser::Browser),
}
impl fmt::Display for Refused {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Self::Ask(why) | Self::Run(why) => f.write_str(why),
		}
	}
}
impl std::error::Error for Refused {}

impl TryFrom<Config> for Seo {
	type Error = eyre::Report;

	fn try_from(c: Config) -> eyre::Result<Self> {
		let dataforseo = c.dataforseo.map(dataforseo::Account::try_from).transpose()?;
		let maps_pack = match c.maps_pack {
			None => None,
			Some(Provider::DataForSeo) => {
				eyre::ensure!(dataforseo.is_some(), "the Maps pack is DataForSEO's, and no DataForSEO account is configured");
				Some(MapsPack::DataForSeo)
			}
			Some(Provider::Browser) => Some(MapsPack::Browser(browser::Browser::try_from(
				c.browser.ok_or_else(|| eyre::eyre!("the Maps pack is the browser's, and no browser is configured"))?,
			)?)),
		};
		Ok(Self { maps_pack, dataforseo })
	}
}

fn json(answer: Result<impl Serialize, Refused>) -> Result<serde_json::Value, Refused> {
	answer.map(|a| serde_json::to_value(a).expect("an answer serialises"))
}
