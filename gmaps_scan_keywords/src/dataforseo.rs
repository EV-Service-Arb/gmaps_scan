//! DataForSEO's Google Ads tasks, one task a request, on the host's account. Every quirk of its answers is
//! read here and nowhere else:
//!
//! ```text
//! the request refused (any status but 20000)              → Run
//! 40102, of its task: answered, of nothing                → Google Ads knows none of them
//! 40101, 40103, 40105–40107, of its task: this task alone → Ask
//! other 401xx, 402xx, of its task: the account            → Run
//! 20000 with `tasks: []` (seen live, billed nothing)      → Ask
//! the task refused otherwise                              → Ask
//! `result: null`                                          → Google Ads knows none of them
//! ```
use std::time::Duration;

use eyre::WrapErr;
use gmaps_scan_core::{
	LatLng,
	keywords::{Ask, Keyword, Terms},
};
use serde_json::{Value, json};

use crate::Refused;

const IDEAS: &str = "/v3/keywords_data/google_ads/keywords_for_keywords/live";
const VOLUMES: &str = "/v3/keywords_data/google_ads/search_volume/live";
/// Where keyword data was once kept under DataForSEO's own request.
const API: &str = "https://api.dataforseo.com";

/// "No Search Results": the task answered, of nothing.
const NOTHING: u64 = 40102;

pub(crate) struct Account {
	http: reqwest::Client,
	origin: String,
	/// `Basic …`.
	auth: String,
}
impl Account {
	pub(crate) async fn answer(&self, ask: &Ask) -> Result<Vec<Keyword>, Refused> {
		let (path, terms) = match ask {
			Ask::Ideas(t) => (IDEAS, t),
			Ask::Volumes(t) => (VOLUMES, t),
		};
		keywords(&self.asked(path, keywords_body(terms)).await?)
	}

	/// The answer to `body` at `path`, once the request and its one task were both answered.
	async fn asked(&self, path: &str, body: Value) -> Result<Value, Refused> {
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

impl TryFrom<crate::DataForSeo> for Account {
	type Error = eyre::Report;

	fn try_from(c: crate::DataForSeo) -> eyre::Result<Self> {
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
fn task(answer: &Value) -> Result<&Value, Refused> {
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

fn keywords_body(k: &Terms) -> Value {
	json!([{ "keywords": k.keywords, "location_coordinate": format!("{},{}", k.at.lat, k.at.lng), "language_code": k.language }])
}

/// Each keyword a Google Ads task gives, with its volume and competition.
pub(crate) fn keywords(answer: &Value) -> Result<Vec<Keyword>, Refused> {
	let task = task(answer)?;
	let changed = |why: String| Refused::Run(format!("DataForSEO's keyword task no longer reads: {why}"));
	match &task["result"] {
		Value::Null => Ok(Vec::new()), // Google Ads knows none of them
		Value::Array(items) => items
			.iter()
			.map(|i| {
				Ok(Keyword {
					keyword: i["keyword"].as_str().ok_or_else(|| changed(format!("an item names no keyword: {i}")))?.to_owned(),
					volume: i["search_volume"].as_u64(),
					competition: match &i["competition_index"] {
						Value::Null => None,
						c => Some(c.as_u64().and_then(|c| u8::try_from(c).ok()).ok_or_else(|| changed(format!("a competition of {c}")))?),
					},
				})
			})
			.collect(),
		r => Err(changed(format!("its result is not a list: {r}"))),
	}
}

pub(crate) fn rekeyed(url: &str, body: &str, answer: &Value) -> eyre::Result<Option<(Ask, Value)>> {
	let parsed: Value = serde_json::from_str(body).wrap_err_with(|| format!("{url}: its body is not JSON: {body}"))?;
	// as keyword data was kept while it was one of several asks, its terms under the ask's own tag
	let held = |terms: &Value| -> eyre::Result<Terms> {
		let mut t = terms.clone();
		t.as_object_mut().ok_or_else(|| eyre::eyre!("{url}: {body} is not an ask"))?.remove("seo");
		serde_json::from_value(t).wrap_err_with(|| format!("{url}: {body} is not keywords' ask"))
	};
	let legacy = |path: &str| -> eyre::Result<(Terms, Value)> {
		let task = &parsed[0];
		let text = |k: &str| task[k].as_str().ok_or_else(|| eyre::eyre!("{url}: no {k} in {body}"));
		let at = text("location_coordinate")?;
		let c: Vec<f64> = at
			.split(',')
			.map(|c| c.parse::<f64>().wrap_err_with(|| format!("{url}: {at} is not a point")))
			.collect::<eyre::Result<_>>()?;
		eyre::ensure!(c.len() == 2, "{url}: {at} is not a point");
		let words: Vec<String> = serde_json::from_value(task["keywords"].clone()).wrap_err_with(|| format!("{url}: its keywords in {body}"))?;
		let terms = Terms::try_new(&words, LatLng { lat: c[0], lng: c[1] }, text("language_code")?).map_err(|e| eyre::eyre!("{url}: {}", e.0))?;
		let held = keywords(answer).map_err(|e| eyre::eyre!("{url} {body}: a held refusal ({path}): {e}"))?;
		Ok((terms, serde_json::to_value(held)?))
	};
	Ok(Some(match url.strip_prefix(API) {
		Some(IDEAS) => {
			let (t, a) = legacy(IDEAS)?;
			(Ask::Ideas(t), a)
		}
		Some(VOLUMES) => {
			let (t, a) = legacy(VOLUMES)?;
			(Ask::Volumes(t), a)
		}
		_ => match url {
			"seo:keyword_ideas" => (Ask::Ideas(held(&parsed)?), answer.clone()),
			"seo:keyword_volumes" => (Ask::Volumes(held(&parsed)?), answer.clone()),
			_ => return Ok(None),
		},
	}))
}
