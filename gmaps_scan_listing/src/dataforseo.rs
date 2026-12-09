//! DataForSEO: its live Google Maps SERP for a listing, its live Business Profile for a place, one task a
//! request, on the host's account. Every quirk of its answers is read here and nowhere else:
//!
//! ```text
//! the request refused (any status but 20000)              → Run
//! 40102, of its task: answered, of nothing                → Maps listed nothing there
//! 40101, 40103, 40105–40107, of its task: this task alone → Ask
//! other 401xx, 402xx, of its task: the account            → Run
//! 20000 with `tasks: []` (seen live, billed nothing)      → Ask
//! the task refused otherwise                              → Ask
//! `items: null`                                           → Maps listed nothing there
//! a SERP is read by the hundred, each hundred a task's price
//! ```
//!
//! A listing over a tile is Maps' "search this area": its list of what the viewport shows, at the zoom whose
//! viewport holds the tile, the places outside the tile dropped. Maps' list reaches past its viewport (a
//! chain's branch tens of km away), so the viewport is what [`VIEWPORT`] measured the bulk of a list in.
use std::time::Duration;

use eyre::WrapErr;
use gmaps_scan_core::{Around, Ask, Kind, Listed, Listee, Listing, Place, Status};
use serde_json::{Value, json};

use crate::Refused;

const MAPS: &str = "/v3/serp/google/maps/live/advanced";
const PROFILE: &str = "/v3/business_data/google/my_business_info/live";
/// What a SERP task is read to and billed by.
pub(crate) const HUNDRED: u8 = 100;
/// A live task's list price in USD, as the recorded answers were billed.
pub(crate) const SERP_USD: f64 = 0.002;
pub(crate) const PROFILE_USD: f64 = 0.0054;
/// Of a desktop SERP, in pixels about its coordinate at any zoom: east, west, north, south. Measured as
/// the middle 90 % of a list's places (`recorded/dataforseo/desktop.json`), so the viewport holds it: the
/// list panel covers the map's west.
pub(crate) const VIEWPORT: Viewport = Viewport {
	west: -200.,
	east: 940.,
	south: -430.,
	north: 430.,
};
/// Metres a pixel spans at zoom 0 on the equator, in Web Mercator.
const M_PER_PX: f64 = 156_543.033_92;
const M_PER_DEG: f64 = 111_320.;

/// "No Search Results": the task answered, of nothing.
const NOTHING: u64 = 40102;

pub(crate) struct Account {
	http: reqwest::Client,
	origin: String,
	/// `Basic …`.
	auth: String,
}
impl Account {
	/// `listing` read to the hundred at or past `depth`, and the USD it was billed.
	pub(crate) async fn listing(&self, listing: &Listing, depth: u8) -> Result<(Listed, f64), Refused> {
		let to = depth.div_ceil(HUNDRED) * HUNDRED;
		let (at, zoom) = framed(listing.around)?;
		let body = json!([{
			"keyword": listing.term,
			"location_coordinate": format!("{:.7},{:.7},{zoom}z", at[0], at[1]),
			"language_code": listing.language,
			"device": "desktop",
			"depth": to,
		}]);
		let answer = self.asked(MAPS, body).await?;
		Ok((listed(&answer, listing.around, to)?, billed(&answer)?))
	}

	/// An `Ask::Place`, found from where a listing named it, and the USD it was billed.
	pub(crate) async fn place(&self, ask: &Ask) -> Result<(Place, f64), Refused> {
		let Ask::Place { id, at, language } = ask else {
			unreachable!("a place is asked of a place's ask")
		};
		let keyword = match id.strip_prefix("cid:") {
			Some(cid) => format!("cid:{cid}"),
			None => format!("place_id:{id}"),
		};
		let body = json!([{ "keyword": keyword, "location_coordinate": format!("{:.7},{:.7}", at[0], at[1]), "language_code": language }]);
		let answer = self.asked(PROFILE, body).await?;
		Ok((profiled(&answer, id)?, billed(&answer)?))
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

/// The USD an answer says it was billed.
pub(crate) fn billed(answer: &Value) -> Result<f64, Refused> {
	answer["cost"]
		.as_f64()
		.ok_or_else(|| Refused::Run(format!("DataForSEO's answer no longer states its cost: {}", answer["cost"])))
}

fn said(v: &Value) -> String {
	match v["status_message"].as_str() {
		Some(m) => format!("{} {m}", v["status_code"]),
		None => v.to_string(),
	}
}

/// A Maps SERP's organic places in its order, each as its item describes it.
fn organic(answer: &Value) -> Result<Vec<Place>, Refused> {
	let task = task(answer)?;
	let changed = |why: String| Refused::Run(format!("DataForSEO's SERP no longer reads: {why}"));
	let items = match &task["result"][0]["items"] {
		Value::Null => return Ok(Vec::new()), // Maps found nothing there
		items => items.as_array().ok_or_else(|| changed(format!("its items are not a list: {items}")))?,
	};
	let mut organic: Vec<&Value> = items.iter().filter(|i| i["type"] == "maps_search").collect();
	organic.sort_by_key(|i| i["rank_group"].as_u64());
	organic.into_iter().map(|i| described(i, &i["work_hours"]).map_err(changed)).collect()
}

/// A SERP read to `to` as a listing about `around`: a tile's, of the places inside it.
pub(crate) fn listed(answer: &Value, around: Around, to: u8) -> Result<Listed, Refused> {
	let mut places = organic(answer)?;
	if let Around::Tile(t) = around {
		places.retain(|p| t.contains(p.at));
	}
	let task = task(answer)?;
	let more = match task["status_code"].as_u64() {
		Some(NOTHING) => false,
		_ =>
			task["result"][0]["items_count"]
				.as_u64()
				.ok_or_else(|| Refused::Run(format!("DataForSEO's SERP no longer counts its items: {}", task["result"][0])))?
				>= u64::from(to),
	};
	Ok(Listed {
		places: places.into_iter().map(Listee::Place).collect(),
		depth: to,
		more,
	})
}

/// A profile's answer as the place it describes.
pub(crate) fn profiled(answer: &Value, id: &str) -> Result<Place, Refused> {
	match &task(answer)?["result"][0]["items"][0] {
		Value::Null => Err(Refused::Ask(format!("DataForSEO found no profile of {id}"))),
		i => described(i, &i["work_time"]["work_hours"]).map_err(|why| Refused::Run(format!("DataForSEO's profile no longer reads: {why}"))),
	}
}

/// A place as a SERP item or a profile describes it: Places' id, else `cid:` and Google's CID; its hours'
/// status in `hours`.
fn described(i: &Value, hours: &Value) -> Result<Place, String> {
	let text = |v: &Value| v.as_str().map(str::to_owned);
	let id = match (i["place_id"].as_str(), i["cid"].as_str()) {
		(Some(id), _) => id.to_owned(),
		(None, Some(cid)) => format!("cid:{cid}"),
		(None, None) => return Err(format!("an item names no place: {i}")),
	};
	Ok(Place {
		name: text(&i["title"]).ok_or_else(|| format!("{id} has no title"))?,
		at: [
			i["latitude"].as_f64().ok_or_else(|| format!("{id} has no latitude"))?,
			i["longitude"].as_f64().ok_or_else(|| format!("{id} has no longitude"))?,
		],
		address: text(&i["address"]),
		rating: i["rating"]["value"].as_f64(),
		reviews: match &i["rating"]["votes_count"] {
			Value::Null => 0, // Maps gives no count where nobody reviewed it
			n => n.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(|| format!("{id}'s review count is {n}"))?,
		},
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
		id,
	})
}

/// Where a SERP of `around` is asked from, [lat, lon], and at what zoom: the tile inside [`VIEWPORT`], or
/// the circle about the coordinate.
pub(crate) fn framed(around: Around) -> Result<([f64; 2], u8), Refused> {
	let mpp = |lat: f64, z: u8| M_PER_PX * lat.to_radians().cos() / f64::from(1u32 << z);
	let v = VIEWPORT;
	let (lat, fits): (f64, Box<dyn Fn(f64) -> bool>) = match around {
		Around::Tile(t) => {
			let lat = (t.lat[0] + t.lat[1]) / 2.;
			let (w, h) = ((t.lon[1] - t.lon[0]) * M_PER_DEG * lat.to_radians().cos(), (t.lat[1] - t.lat[0]) * M_PER_DEG);
			(lat, Box::new(move |m| (v.east - v.west) * m >= w && (v.north - v.south) * m >= h))
		}
		Around::Near { at, radius_m } => (at[0], Box::new(move |m| v.east.min(-v.west).min(v.north).min(-v.south) * m >= radius_m)),
	};
	let zoom = (3..=21u8)
		.rev()
		.find(|&z| fits(mpp(lat, z)))
		.ok_or_else(|| Refused::Ask(format!("no viewport of Maps' holds {around:?}")))?;
	let at = match around {
		Around::Near { at, .. } => at,
		Around::Tile(t) => {
			let m = mpp(lat, zoom);
			let ([lat, lon], east, north) = ([(t.lat[0] + t.lat[1]) / 2., (t.lon[0] + t.lon[1]) / 2.], (v.east + v.west) / 2. * m, (v.north + v.south) / 2. * m);
			[lat - north / M_PER_DEG, lon - east / (M_PER_DEG * lat.to_radians().cos())]
		}
	};
	Ok((at, zoom))
}

/// A viewport about its coordinate, in pixels, north and east positive.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Viewport {
	pub west: f64,
	pub east: f64,
	pub south: f64,
	pub north: f64,
}
