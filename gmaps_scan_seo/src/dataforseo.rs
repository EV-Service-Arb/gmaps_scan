//! DataForSEO: its live Google Maps SERP for the Maps pack, its Google Ads tasks for keywords, one task a
//! request, on the host's account. Every quirk of its answers is read here and nowhere else:
//!
//! ```text
//! the request refused (any status but 20000)               → Run
//! 401xx, 402xx, of the request or of its task: the account → Run
//! 20000 with `tasks: []` (seen live, billed nothing)       → Ask
//! the task refused otherwise                               → Ask
//! `items: null`                                            → Maps listed nothing there
//! ```
use std::time::Duration;

use eyre::WrapErr;
use gmaps_scan_core::{
	LatLng,
	scan::Place,
	seo::{self, Keyword, Keywords, Pack},
};
use serde_json::{Value, json};

use crate::Refused;

const MAPS: &str = "/v3/serp/google/maps/live/advanced";
const IDEAS: &str = "/v3/keywords_data/google_ads/keywords_for_keywords/live";
const VOLUMES: &str = "/v3/keywords_data/google_ads/search_volume/live";
/// Where every legacy request was asked.
const API: &str = "https://api.dataforseo.com";

pub(crate) struct Account {
	http: reqwest::Client,
	origin: String,
	/// `Basic …`.
	auth: String,
}
impl Account {
	pub(crate) async fn pack(&self, ask: &seo::Ask) -> Result<Pack, Refused> {
		let answer = self.asked(MAPS, maps_body(ask)).await?;
		read(&answer)
	}

	pub(crate) async fn ideas(&self, k: &Keywords) -> Result<Vec<Keyword>, Refused> {
		keywords(&self.asked(IDEAS, keywords_body(k)).await?)
	}

	pub(crate) async fn volumes(&self, k: &Keywords) -> Result<Vec<Keyword>, Refused> {
		keywords(&self.asked(VOLUMES, keywords_body(k)).await?)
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
		Some(20000) => Ok(task),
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

fn maps_body(ask: &seo::Ask) -> Value {
	let seo::Ask::MapsPack {
		term,
		at,
		zoom,
		device,
		language,
		depth,
	} = ask
	else {
		unreachable!("a pack is asked of a Maps pack ask")
	};
	json!([{
		"keyword": term,
		"location_coordinate": format!("{},{},{zoom}z", at[0], at[1]),
		"language_code": language,
		"device": device,
		"depth": depth,
	}])
}

fn keywords_body(k: &Keywords) -> Value {
	json!([{ "keywords": k.keywords, "location_coordinate": format!("{},{}", k.at.lat, k.at.lng), "language_code": k.language }])
}

/// A Maps SERP's organic places in its order: Places' id, else `cid:` and Google's CID where Maps gives
/// it none; each as its item describes it.
pub(crate) fn read(answer: &Value) -> Result<Pack, Refused> {
	let task = task(answer)?;
	let changed = |why: String| Refused::Run(format!("DataForSEO's SERP no longer reads as a pack: {why}"));
	let items = match &task["result"][0]["items"] {
		Value::Null => return Ok(Pack::default()), // Maps found nothing there
		items => items.as_array().ok_or_else(|| changed(format!("its items are not a list: {items}")))?,
	};
	let mut organic: Vec<&Value> = items.iter().filter(|i| i["type"] == "maps_search").collect();
	organic.sort_by_key(|i| i["rank_group"].as_u64());
	let places = organic
		.into_iter()
		.map(|i| {
			let id = match (i["place_id"].as_str(), i["cid"].as_str()) {
				(Some(id), _) => id.to_owned(),
				(None, Some(cid)) => format!("cid:{cid}"),
				(None, None) => return Err(changed(format!("an item names no place: {i}"))),
			};
			Ok(Place {
				name: i["title"].as_str().ok_or_else(|| changed(format!("{id} has no title")))?.to_owned(),
				at: [
					i["latitude"].as_f64().ok_or_else(|| changed(format!("{id} has no latitude")))?,
					i["longitude"].as_f64().ok_or_else(|| changed(format!("{id} has no longitude")))?,
				],
				rating: i["rating"]["value"].as_f64(),
				reviews: match &i["rating"]["votes_count"] {
					Value::Null => 0, // Maps gives no count where nobody reviewed it
					n => n.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(|| changed(format!("{id}'s review count is {n}")))?,
				},
				category: i["category"].as_str().map(str::to_owned),
				status: None,
				id,
			})
		})
		.collect::<Result<_, _>>()?;
	Ok(Pack { places })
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

pub(crate) fn rekeyed(url: &str, body: &str, answer: &Value) -> eyre::Result<(seo::Ask, Value)> {
	let path = url.strip_prefix(API).ok_or_else(|| eyre::eyre!("{url} is no request this crate keyed answers by"))?;
	let body: Value = serde_json::from_str(body).wrap_err_with(|| format!("{url}: its body is not JSON: {body}"))?;
	let task = &body[0];
	let text = |k: &str| task[k].as_str().ok_or_else(|| eyre::eyre!("{url}: no {k} in {body}"));
	let refused = |e: Refused| eyre::eyre!("{url} {body}: a held refusal: {e}");
	let coords = |s: &str| -> eyre::Result<Vec<f64>> { s.split(',').map(|c| c.parse::<f64>().wrap_err_with(|| format!("{url}: {s} is not a point"))).collect() };
	match path {
		MAPS => {
			let at = text("location_coordinate")?;
			let (point, zoom) = at.rsplit_once(',').ok_or_else(|| eyre::eyre!("{url}: {at} is not a point at a zoom"))?;
			let c = coords(point)?;
			eyre::ensure!(c.len() == 2, "{url}: {at} is not a point at a zoom");
			let ask = seo::Ask::MapsPack {
				term: text("keyword")?.to_owned(),
				at: [c[0], c[1]],
				zoom: zoom.strip_suffix('z').and_then(|z| z.parse().ok()).ok_or_else(|| eyre::eyre!("{url}: {at} has no zoom"))?,
				device: serde_json::from_value(task["device"].clone()).wrap_err_with(|| format!("{url}: its device in {body}"))?,
				language: text("language_code")?.to_owned(),
				depth: task["depth"]
					.as_u64()
					.and_then(|d| u8::try_from(d).ok())
					.ok_or_else(|| eyre::eyre!("{url}: no depth in {body}"))?,
			};
			Ok((ask, serde_json::to_value(read(answer).map_err(refused)?)?))
		}
		IDEAS | VOLUMES => {
			let c = coords(text("location_coordinate")?)?;
			eyre::ensure!(c.len() == 2, "{url}: {body} is not a point");
			let words: Vec<String> = serde_json::from_value(task["keywords"].clone()).wrap_err_with(|| format!("{url}: its keywords in {body}"))?;
			let k = Keywords::try_new(&words, LatLng { lat: c[0], lng: c[1] }, text("language_code")?).map_err(|e| eyre::eyre!("{url}: {}", e.0))?;
			let answer = serde_json::to_value(keywords(answer).map_err(refused)?)?;
			Ok((if path == IDEAS { seo::Ask::KeywordIdeas(k) } else { seo::Ask::KeywordVolumes(k) }, answer))
		}
		_ => eyre::bail!("{url} is no request this crate keyed answers by"),
	}
}
