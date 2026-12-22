#![doc = include_str!("../README.md")]

use std::time::Duration;

use eyre::WrapErr;
use gmaps_scan_core::ask::Refused;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// "No Search Results": the task answered, of nothing.
pub const NOTHING: u64 = 40102;

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DataForSeo {
	pub login: String,
	pub password: String,
	/// `https://api.dataforseo.com`, or its sandbox `https://sandbox.dataforseo.com` (made-up answers, nothing billed).
	pub origin: String,
}

pub struct Account {
	http: reqwest::Client,
	origin: String,
	/// `Basic …`.
	auth: String,
}
impl Account {
	/// The answer to `body` at `path`, once the request and its one task were both answered.
	pub async fn asked(&self, path: &str, body: Value) -> Result<Value, Refused> {
		let failed = |e: reqwest::Error| Refused::Run(format!("asking DataForSEO: {e}"));
		let resp = self
			.http
			.post(format!("{}{path}", self.origin))
			.header(reqwest::header::AUTHORIZATION, &self.auth)
			.header(reqwest::header::CONTENT_TYPE, "application/json")
			.body(body.to_string())
			.send()
			.await
			.map_err(failed)?;
		let status = resp.status();
		let text = resp.text().await.map_err(failed)?;
		let answer: Value = serde_json::from_str(&text).map_err(|_| Refused::Run(format!("DataForSEO answered {status} with non-JSON: {text}")))?;
		if !status.is_success() {
			return Err(Refused::Run(format!("DataForSEO refused the request: {status} {}", said(&answer))));
		}
		task(&answer)?;
		Ok(answer)
	}
}

impl TryFrom<DataForSeo> for Account {
	type Error = eyre::Report;

	fn try_from(c: DataForSeo) -> eyre::Result<Self> {
		use base64::Engine;
		let origin = url::Url::parse(&c.origin).wrap_err_with(|| format!("DataForSEO's origin {:?} is not a URL", c.origin))?;
		eyre::ensure!(
			matches!(origin.scheme(), "https" | "http") && origin.path() == "/" && origin.query().is_none() && origin.username().is_empty(),
			"DataForSEO's origin {:?} is not an origin alone",
			c.origin
		);
		eyre::ensure!(
			!c.login.is_empty() && !c.password.is_empty(),
			"DataForSEO's login and password are both set, or the account is not"
		);
		let _ = rustls::crypto::ring::default_provider().install_default(); //IGNORED_ERROR: Err is "a provider is already installed", which is all reqwest needs
		Ok(Self {
			http: reqwest::Client::builder().timeout(Duration::from_secs(120)).build()?,
			origin: c.origin.trim_end_matches('/').to_owned(),
			auth: format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", c.login, c.password))),
		})
	}
}

/// The one task of an answer, once the request and it were both answered.
pub fn task(answer: &Value) -> Result<&Value, Refused> {
	if answer["status_code"] != 20000 {
		return Err(Refused::Run(format!("DataForSEO refused the request: {}", said(answer))));
	}
	let Some(task) = answer["tasks"].as_array().and_then(|t| t.first()) else {
		return Err(Refused::Ask(format!("DataForSEO answered with no task ({} asked), billing nothing", answer["tasks_count"])));
	};
	match task["status_code"].as_u64() {
		Some(20000 | NOTHING) => Ok(task),
		Some(40101 | 40103 | 40105..=40107) => Err(Refused::Ask(format!("DataForSEO refused it: {}", said(task)))),
		Some(40100..=40299) => Err(Refused::Run(format!("DataForSEO refused the account: {}", said(task)))),
		_ => Err(Refused::Ask(format!("DataForSEO refused it: {}", said(task)))),
	}
}

fn said(v: &Value) -> String {
	match v["status_message"].as_str() {
		Some(m) => format!("{} {m}", v["status_code"]),
		None => v.to_string(),
	}
}
