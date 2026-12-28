#![doc = include_str!("../README.md")]

use std::time::Duration;

use eyre::WrapErr;
use gmaps_scan_core::{Kind, Place, Profile, Status, ask::Refused};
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

/// A Maps SERP's organic places in its order, ads left out, each as its item describes it.
pub fn organic(answer: &Value) -> Result<Vec<Place>, Refused> {
	let task = task(answer)?;
	let changed = |why: String| Refused::Run(format!("DataForSEO's SERP no longer reads: {why}"));
	let items = match &task["result"][0]["items"] {
		Value::Null => return Ok(Vec::new()), // Maps found nothing there
		items => items.as_array().ok_or_else(|| changed(format!("its items are not a list: {items}")))?,
	};
	let mut organic: Vec<&Value> = items.iter().filter(|i| i["type"] == "maps_search").collect();
	organic.sort_by_key(|i| i["rank_group"].as_u64());
	organic.into_iter().map(|i| described(i).map_err(changed)).collect()
}

/// A place as a SERP's item or a profile describes it: Places' id, else `cid:` and Google's CID.
pub fn described(i: &Value) -> Result<Place, String> {
	let text = |v: &Value| v.as_str().map(str::to_owned);
	let id = match (i["place_id"].as_str(), i["cid"].as_str()) {
		(Some(id), _) => id.to_owned(),
		(None, Some(cid)) => format!("cid:{cid}"),
		(None, None) => return Err(format!("an item names no place: {i}")),
	};
	let count = |v: &Value, what: &str| match v {
		Value::Null => Ok(None),
		n => n.as_u64().and_then(|n| u32::try_from(n).ok()).map(Some).ok_or_else(|| format!("{id}'s {what} is {n}")),
	};
	// a profile keeps its hours a level under where a SERP's item does
	let hours = match &i["work_time"] {
		Value::Null => &i["work_hours"],
		t => &t["work_hours"],
	};
	Ok(Place {
		name: text(&i["title"]).ok_or_else(|| format!("{id} has no title"))?,
		at: [
			i["latitude"].as_f64().ok_or_else(|| format!("{id} has no latitude"))?,
			i["longitude"].as_f64().ok_or_else(|| format!("{id} has no longitude"))?,
		],
		address: text(&i["address"]),
		rating: i["rating"]["value"].as_f64(),
		reviews: count(&i["rating"]["votes_count"], "review count")?.unwrap_or(0), // Maps gives no count where nobody reviewed it
		website: text(&i["url"]),
		phone: text(&i["phone"]),
		status: match hours["current_status"].as_str() {
			None => None,
			Some("open" | "close") => Some(Status::Operational),
			Some("temporarily_closed") => Some(Status::ClosedTemporarily),
			Some("closed_forever") => Some(Status::ClosedPermanently),
			Some(s) => return Err(format!("{id}'s status is {s:?}")),
		},
		kind: text(&i["category"]).map(|label| Kind::Category {
			id: i["category_ids"][0].as_str().map(|c| format!("gcid:{c}")),
			label,
		}),
		profile: Profile {
			also: also(i),
			open: match hours["current_status"].as_str() {
				Some("open") => Some(true),
				Some("close") => Some(false),
				_ => None,
			},
			claimed: i["is_claimed"].as_bool(),
			photos: count(&i["total_photos"], "photo count")?,
			stars: match &i["rating_distribution"] {
				Value::Null => None,
				d => {
					let mut stars = [0; 5];
					for (n, s) in stars.iter_mut().zip(["1", "2", "3", "4", "5"]) {
						*n = count(&d[s], "count of a star")?.ok_or_else(|| format!("{id}'s reviews are not told by star: {d}"))?;
					}
					Some(stars)
				}
			},
		},
		id,
	})
}

/// The categories past an item's first, each with its id where the item gives as many ids as categories: they
/// are lists apart. None where it names no category at all.
fn also(i: &Value) -> Option<Vec<Kind>> {
	i["category"].as_str()?;
	let labels: Vec<&str> = i["additional_categories"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
	let ids: Vec<&str> = i["category_ids"].as_array().into_iter().flatten().skip(1).filter_map(Value::as_str).collect();
	let paired = ids.len() == labels.len();
	Some(
		labels
			.iter()
			.enumerate()
			.map(|(n, label)| Kind::Category {
				id: paired.then(|| format!("gcid:{}", ids[n])),
				label: (*label).to_owned(),
			})
			.collect(),
	)
}

fn said(v: &Value) -> String {
	match v["status_message"].as_str() {
		Some(m) => format!("{} {m}", v["status_code"]),
		None => v.to_string(),
	}
}
