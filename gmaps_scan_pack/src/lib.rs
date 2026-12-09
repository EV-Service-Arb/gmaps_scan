#![doc = include_str!("../README.md")]

mod browser;
#[cfg(test)]
mod conformance;
mod dataforseo;

use std::{fmt, path::PathBuf};

use gmaps_scan_core::pack::{Pack, PackAt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What answers the Maps pack, as its host configured it.
pub struct Packs(Source);

enum Source {
	DataForSeo(dataforseo::Account),
	Browser(browser::Browser),
}

impl Packs {
	pub async fn answer(&self, at: &PackAt) -> Result<Pack, Refused> {
		match &self.0 {
			Source::DataForSeo(a) => a.pack(at).await,
			Source::Browser(b) => b.pack(at).await,
		}
	}
}

/// What answers the Maps pack: named here, and nowhere else.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Config {
	/// Its live Google Maps SERP, on this account.
	#[serde(rename = "dataforseo")]
	DataForSeo(DataForSeo),
	/// Maps itself, read in a headless Chromium of this crate's own.
	Browser(Browser),
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DataForSeo {
	pub login: String,
	pub password: String,
	/// `https://api.dataforseo.com`, or its sandbox `https://sandbox.dataforseo.com` (made-up answers, nothing billed).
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
impl fmt::Display for Refused {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Self::Ask(why) | Self::Run(why) => f.write_str(why),
		}
	}
}
impl std::error::Error for Refused {}

impl TryFrom<Config> for Packs {
	type Error = eyre::Report;

	fn try_from(c: Config) -> eyre::Result<Self> {
		Ok(Self(match c {
			Config::DataForSeo(a) => Source::DataForSeo(dataforseo::Account::try_from(a)?),
			Config::Browser(b) => Source::Browser(browser::Browser::try_from(b)?),
		}))
	}
}

/// A pack a host held under a request it was once keyed by, re-expressed as the ask it answers and its
/// neutral form; none for a request no pack was ever kept under; an error for an answer that is a refusal.
// shortcut: exists for the hosts' caches' migrations, out once no cache holds such a row
pub fn rekeyed(url: &str, body: &str, answer: &serde_json::Value) -> eyre::Result<Option<(PackAt, serde_json::Value)>> {
	dataforseo::rekeyed(url, body, answer)
}
