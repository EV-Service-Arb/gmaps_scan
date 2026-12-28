//! DataForSEO: its live Google Maps SERP for a listing, its live Business Profile for a place, one task a
//! request, on the host's account (gmaps_scan_dataforseo reads its status). A task answered of nothing, or with
//! `items: null`, is Maps listing nothing there; a SERP is read by the hundred, each hundred a task's price.
//!
//! A listing over a tile is Maps' "search this area": its list of what the viewport shows, at the zoom whose
//! viewport holds the tile, the places outside the tile dropped. Maps' list reaches past its viewport (a
//! chain's branch tens of km away), so the viewport is what [`VIEWPORT`] measured the bulk of a list in.
use gmaps_scan_core::{Around, Ask, Listed, Listee, Listing, Place};
use gmaps_scan_dataforseo::{Account, NOTHING, described, organic};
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

/// `listing` read to the hundred at or past `depth`, and the USD it was billed.
pub(crate) async fn listing(account: &Account, listing: &Listing, depth: u8) -> Result<(Listed, f64), Refused> {
	let to = depth.div_ceil(HUNDRED) * HUNDRED;
	let (at, zoom) = framed(listing.around)?;
	let body = json!([{
		"keyword": listing.term,
		"location_coordinate": format!("{:.7},{:.7},{zoom}z", at[0], at[1]),
		"language_code": listing.language,
		"device": "desktop",
		"depth": to,
	}]);
	let answer = account.asked(MAPS, body).await?;
	Ok((listed(&answer, listing.around, to)?, billed(&answer)?))
}

/// An `Ask::Place`, found from where a listing named it, and the USD it was billed.
pub(crate) async fn place(account: &Account, ask: &Ask) -> Result<(Place, f64), Refused> {
	let Ask::Place { id, at, language } = ask else {
		unreachable!("a place is asked of a place's ask")
	};
	let keyword = match id.strip_prefix("cid:") {
		Some(cid) => format!("cid:{cid}"),
		None => format!("place_id:{id}"),
	};
	let body = json!([{ "keyword": keyword, "location_coordinate": format!("{:.7},{:.7}", at[0], at[1]), "language_code": language }]);
	let answer = account.asked(PROFILE, body).await?;
	Ok((profiled(&answer, id)?, billed(&answer)?))
}

/// The one task of an answer, its refusal this crate's.
fn task(answer: &Value) -> Result<&Value, Refused> {
	Ok(gmaps_scan_dataforseo::task(answer)?)
}

/// The USD an answer says it was billed.
pub(crate) fn billed(answer: &Value) -> Result<f64, Refused> {
	answer["cost"]
		.as_f64()
		.ok_or_else(|| Refused::Run(format!("DataForSEO's answer no longer states its cost: {}", answer["cost"])))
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
		i => described(i).map_err(|why| Refused::Run(format!("DataForSEO's profile no longer reads: {why}"))),
	}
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
