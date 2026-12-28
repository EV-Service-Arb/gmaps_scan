//! Google Places (New): a listing is Text Search, its pages chained inside the one ask; a place is Place
//! Details. Every Places quirk is read here and nowhere else:
//!
//! ```text
//! Tile        → `locationRestriction.rectangle`        Near → `locationBias.circle`
//! Ids         → `places.id,nextPageToken` (Essentials IDs Only)
//! Described   → FIELDS: Enterprise, for the rating, the website and the phone the map shows
//! a page of 20, a `nextPageToken` behind it, none past the third: a full third is cut short, not ended
//! 429 / 403 a quota or billing names → Key       other 4xx → Run       5xx → Ask
//! ```
use std::time::Duration;

use eyre::WrapErr;
use gmaps_scan_core::{Around, Ask, Country, Fields, Key, Kind, Listed, Listee, Listing, Place, Profile, Status};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Refused;

const FIELDS: &str = "places.id,places.displayName,places.formattedAddress,places.location,places.rating,places.userRatingCount,\
	places.types,places.primaryType,places.primaryTypeDisplayName,places.businessStatus,places.websiteUri,places.nationalPhoneNumber,nextPageToken";
const IDS: &str = "places.id,nextPageToken";
/// A place as a listing's FIELDS describe it.
const DETAILS: &str = "id,displayName,formattedAddress,location,rating,userRatingCount,types,primaryType,primaryTypeDisplayName,businessStatus,websiteUri,nationalPhoneNumber";
pub(crate) const PAGE: u8 = 20;
/// Places hands back no page past it.
pub(crate) const PAGES: u8 = 3;
/// Where every legacy request was asked.
const API: &str = "https://places.googleapis.com";

/// Why a key is done for a window, as Google's refusal says it. Only a refusal says so: no API key can
/// read what is left of its project's quota.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Spent {
	/// A quota of its project's.
	Quota {
		/// `SearchTextRequestPerDayPerProject` and the like.
		limit: String,
		/// What the quota allows, as Google spells it.
		value: String,
		/// Unix seconds its window rolls over at.
		reset: u64,
		/// The project's number, where the quota is raised.
		project: String,
	},
	/// Its project's billing is off, which is what an ended trial looks like: back once a person fixes it.
	Billing,
}
impl Spent {
	/// What a refusal of Google's says of its key, if it says the key is done for a window. Anything else —
	/// a malformed request, a key with the wrong referrer — is none: another key would spend its project's
	/// quota on the same mistake.
	pub fn of(body: &str) -> Option<Self> {
		let v = serde_json::from_str::<Value>(body).ok()?; // not JSON: no reason given, the refusal is said as it came
		let details = v["error"]["details"].as_array()?;
		if details.iter().any(|d| d["reason"].as_str() == Some("BILLING_DISABLED")) {
			return Some(Self::Billing);
		}
		if v["error"]["status"].as_str() != Some("RESOURCE_EXHAUSTED") {
			return None;
		}
		details.iter().map(|d| &d["metadata"]).find_map(|m| {
			let limit = m["quota_limit"].as_str()?;
			let start: u64 = m["window_start_time"].as_str()?.parse().ok()?;
			Some(Self::Quota {
				limit: limit.to_owned(),
				value: m["quota_limit_value"].as_str()?.to_owned(),
				reset: start + if limit.contains("PerMinute") { 60 } else { 86_400 },
				project: m["consumer"].as_str()?.strip_prefix("projects/")?.to_owned(),
			})
		})
	}
}

pub(crate) struct Places {
	http: reqwest::Client,
	origin: String,
}
impl Places {
	/// `listing` read to `depth` on `key`, and the requests it took.
	pub(crate) async fn listing(&self, key: &str, listing: &Listing, depth: u8, fields: Fields) -> Result<(Listed, u32), Refused> {
		let mut body = first(listing);
		let (mut pages, mut places) = (Vec::new(), Vec::new());
		while pages.len() < usize::from(depth.div_ceil(PAGE)) {
			let page = self
				.asked(
					key,
					self.http
						.post(format!("{}/v1/places:searchText", self.origin))
						.header(reqwest::header::CONTENT_TYPE, "application/json")
						.body(body.to_string()),
					Mask::Listing(fields),
				)
				.await?;
			places.extend(listees(&page, fields).map_err(Refused::Run)?);
			let token = page["nextPageToken"].as_str().map(str::to_owned);
			pages.push(page);
			match token {
				None => break,
				Some(t) => body["pageToken"] = t.into(),
			}
		}
		let units = u32::try_from(pages.len()).expect("at most three pages");
		Ok((listed(&pages, places, depth.div_ceil(PAGE) * PAGE), units))
	}

	/// An `Ask::Place`, on `key`.
	pub(crate) async fn place(&self, key: &str, ask: &Ask) -> Result<Place, Refused> {
		let Ask::Place { id, language, .. } = ask else {
			unreachable!("a place is asked of a place's ask")
		};
		let answer = self
			.asked(key, self.http.get(format!("{}/v1/places/{id}?languageCode={language}", self.origin)), Mask::Details)
			.await?;
		described(&answer).map_err(Refused::Run)
	}

	async fn asked(&self, key: &str, req: reqwest::RequestBuilder, mask: Mask) -> Result<Value, Refused> {
		let failed = |e: reqwest::Error| Refused::Run(format!("asking Google Places: {e}"));
		let mask = match mask {
			Mask::Listing(Fields::Ids) => IDS,
			Mask::Listing(Fields::Described) => FIELDS,
			Mask::Details => DETAILS,
		};
		let resp = req.header("X-Goog-Api-Key", key).header("X-Goog-FieldMask", mask).send().await.map_err(failed)?;
		let status = resp.status().as_u16();
		let text = resp.text().await.map_err(failed)?;
		if status != 200 {
			eprintln!("Google Places answered {status}: {text}");
		}
		answered(status, &text)
	}
}

/// The field mask a request is sent with.
#[derive(Clone, Copy)]
pub(crate) enum Mask {
	Listing(Fields),
	Details,
}

/// A request's list price in USD by its mask's SKU, before Google's monthly free calls.
pub(crate) fn usd(mask: Mask) -> f64 {
	match mask {
		Mask::Listing(Fields::Ids) => 0.,          // Text Search Essentials (IDs Only)
		Mask::Listing(Fields::Described) => 0.035, // Text Search Enterprise
		Mask::Details => 0.020,                    // Place Details Enterprise
	}
}

/// What Places answered with `status`: its JSON, or what its refusal says.
pub(crate) fn answered(status: u16, text: &str) -> Result<Value, Refused> {
	match status {
		200 => serde_json::from_str(text).map_err(|_| Refused::Run(format!("Google Places answered with non-JSON: {text}"))),
		_ if let Some(spent) = Spent::of(text) => Err(Refused::Key(spent)),
		500.. => Err(Refused::Ask(format!("Google Places failed, and is asked again on a resume: {status} {}", said(text)))),
		_ => Err(Refused::Run(format!("Google Places refused it: {status} {}", said(text)))),
	}
}

impl TryFrom<crate::Places> for Places {
	type Error = eyre::Report;

	fn try_from(c: crate::Places) -> eyre::Result<Self> {
		let origin = url::Url::parse(&c.origin).wrap_err_with(|| format!("Google Places' origin {:?} is not a URL", c.origin))?;
		eyre::ensure!(
			matches!(origin.scheme(), "https" | "http") && origin.path() == "/" && origin.query().is_none(),
			"Google Places' origin {:?} is not an origin alone",
			c.origin
		);
		let _ = rustls::crypto::ring::default_provider().install_default(); //IGNORED_ERROR: Err is "a provider is already installed", which is all reqwest needs
		Ok(Self {
			http: reqwest::Client::builder().timeout(Duration::from_secs(30)).build()?,
			origin: c.origin.trim_end_matches('/').to_owned(),
		})
	}
}

impl std::fmt::Display for Spent {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::Quota { limit, value, reset, project } => write!(
				f,
				"Google Places' quota is spent: this key's project is allowed {value} by {limit}, until {:02}:{:02} UTC. Raise it at https://console.cloud.google.com/apis/api/places.googleapis.com/quotas?project={project}",
				(reset % 86_400).div_euclid(3600),
				(reset % 3600).div_euclid(60)
			),
			Self::Billing => f.write_str("Google Places refused this key: its project's billing is disabled"),
		}
	}
}

/// The first page `listing` asks.
pub(crate) fn first(listing: &Listing) -> Value {
	let at = |p: [f64; 2]| json!({"latitude": p[0], "longitude": p[1]});
	let mut body = json!({"textQuery": listing.term, "pageSize": PAGE, "languageCode": listing.language});
	match listing.around {
		Around::Tile(t) => body["locationRestriction"] = json!({"rectangle": {"low": at([t.lat[0], t.lon[0]]), "high": at([t.lat[1], t.lon[1]])}}),
		Around::Near { at: c, radius_m } => body["locationBias"] = json!({"circle": {"center": at(c), "radius": radius_m}}),
	}
	body
}

/// Pages read to `depth`: a token behind the last, or a full third, says more is behind.
pub(crate) fn listed(pages: &[Value], places: Vec<Listee>, depth: u8) -> Listed {
	let last = pages.last().expect("a listing reads its first page");
	let full = |p: &Value| p["places"].as_array().is_some_and(|l| l.len() == usize::from(PAGE));
	Listed {
		places,
		depth,
		more: last.get("nextPageToken").is_some() || (pages.len() == usize::from(PAGES) && full(last)),
	}
}

pub(crate) fn listees(page: &Value, fields: Fields) -> Result<Vec<Listee>, String> {
	let places = match page.get("places") {
		None => return Ok(Vec::new()), // Places leaves the list out when it found nothing
		Some(p) => p.as_array().ok_or_else(|| format!("Places' places are not a list: {p}"))?,
	};
	places
		.iter()
		.map(|p| match fields {
			Fields::Ids => Ok(Listee::Id(p["id"].as_str().ok_or_else(|| format!("Places listed a place without an id: {p}"))?.to_owned())),
			Fields::Described => described(p).map(Listee::Place),
		})
		.collect()
}

/// A place as Places describes it.
pub(crate) fn described(p: &Value) -> Result<Place, String> {
	let text = |v: &Value| v.as_str().map(str::to_owned);
	let id = p["id"].as_str().ok_or_else(|| format!("Places described a place without an id: {p}"))?;
	let no = |what: &str| format!("Places described {id} without {what}: {p}");
	Ok(Place {
		id: id.to_owned(),
		name: text(&p["displayName"]["text"]).ok_or_else(|| no("a name"))?,
		at: [
			p["location"]["latitude"].as_f64().ok_or_else(|| no("a location"))?,
			p["location"]["longitude"].as_f64().ok_or_else(|| no("a location"))?,
		],
		address: text(&p["formattedAddress"]),
		rating: p["rating"].as_f64(),
		reviews: match &p["userRatingCount"] {
			Value::Null => 0, // Places leaves the count out where nobody reviewed it
			n => n.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(|| no("a review count"))?,
		},
		website: text(&p["websiteUri"]),
		phone: text(&p["nationalPhoneNumber"]),
		status: match p["businessStatus"].as_str() {
			None => None,
			Some("OPERATIONAL") => Some(Status::Operational),
			Some("CLOSED_TEMPORARILY") => Some(Status::ClosedTemporarily),
			Some("CLOSED_PERMANENTLY") => Some(Status::ClosedPermanently),
			Some(s) => return Err(format!("Places describes {id} as {s:?}, which this does not read")),
		},
		kind: text(&p["primaryType"]).map(|id| Kind::Type {
			id,
			label: text(&p["primaryTypeDisplayName"]["text"]),
		}),
		profile: Profile {
			also: p["types"].as_array().map(|t| {
				t.iter()
					.filter_map(Value::as_str)
					.filter(|t| Some(*t) != p["primaryType"].as_str())
					.map(|t| Kind::Type { id: t.to_owned(), label: None })
					.collect()
			}),
			..Profile::default()
		},
	})
}

/// Google's message in a refusal, else the refusal as it came.
fn said(text: &str) -> String {
	// not JSON, or no message in it: the body is all there is to tell
	serde_json::from_str::<Value>(text)
		.ok()
		.and_then(|v| v["error"]["message"].as_str().map(str::to_owned))
		.unwrap_or_else(|| text.to_owned())
}

/// A legacy text search held under its request: its first page's body, the answers to it and to each page
/// chained after it by token, in order, re-expressed as the listing it answers asked in `country`'s language.
pub(crate) fn rekeyed_listing(body: &str, pages: &[&Value], country: Country) -> eyre::Result<(Key, Value)> {
	let b: Value = serde_json::from_str(body).wrap_err_with(|| format!("a held search's body is not JSON: {body}"))?;
	eyre::ensure!(b.get("pageToken").is_none() && b.get("languageCode").is_none(), "{body} is not a legacy first page");
	eyre::ensure!((1..=usize::from(PAGES)).contains(&pages.len()), "{body}: {} pages", pages.len());
	let point = |p: &Value| -> eyre::Result<[f64; 2]> {
		Ok([
			p["latitude"].as_f64().ok_or_else(|| eyre::eyre!("{body}: a point without its latitude"))?,
			p["longitude"].as_f64().ok_or_else(|| eyre::eyre!("{body}: a point without its longitude"))?,
		])
	};
	let around = match (b.pointer("/locationRestriction/rectangle"), b.pointer("/locationBias/circle")) {
		(Some(r), None) => {
			let (lo, hi) = (point(&r["low"])?, point(&r["high"])?);
			Around::Tile(gmaps_scan_core::grid::Bbox {
				lat: [lo[0], hi[0]],
				lon: [lo[1], hi[1]],
			})
		}
		(None, Some(c)) => Around::Near {
			at: point(&c["center"])?,
			radius_m: c["radius"].as_f64().ok_or_else(|| eyre::eyre!("{body}: a circle without its radius"))?,
		},
		_ => eyre::bail!("{body}: neither restricted to a rectangle nor biased to a circle"),
	};
	let listing = Listing {
		term: b["textQuery"].as_str().ok_or_else(|| eyre::eyre!("{body}: no textQuery"))?.to_owned(),
		around,
		language: country.language().to_owned(),
	};
	let pages: Vec<Value> = pages.iter().map(|&p| p.clone()).collect();
	for p in &pages {
		eyre::ensure!(p.get("error").is_none(), "{body}: a held refusal: {p}");
	}
	let described = pages.iter().flat_map(|p| p["places"].as_array().into_iter().flatten()).any(|p| p.get("displayName").is_some());
	let fields = if described { Fields::Described } else { Fields::Ids };
	let mut places = Vec::new();
	for p in &pages {
		places.extend(listees(p, fields).map_err(|e| eyre::eyre!("{body}: {e}"))?);
	}
	let depth = u8::try_from(pages.len()).expect("at most three") * PAGE;
	Ok((Key::Listing(listing), serde_json::to_value(listed(&pages, places, depth))?))
}

/// A legacy Place Details answer held under its URL, as the place it describes.
pub(crate) fn rekeyed_place(url: &str, answer: &Value) -> eyre::Result<(Key, Value)> {
	let id = url
		.strip_prefix(API)
		.and_then(|p| p.strip_prefix("/v1/places/"))
		.ok_or_else(|| eyre::eyre!("{url} is no place's details"))?;
	eyre::ensure!(answer.get("error").is_none(), "{url}: a held refusal: {answer}");
	let place = described(answer).map_err(|e| eyre::eyre!("{url}: {e}"))?;
	eyre::ensure!(place.id == id, "{url} answered for {}", place.id);
	Ok((Key::Place { id: id.to_owned() }, serde_json::to_value(place)?))
}
