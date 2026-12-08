//! A scan out of what the work dir's [`Held`] holds since it began ([`Work::since`]): what a run of it
//! buys next, and what it reads. A scan asks every answer again, so what it is read from is only ever
//! its own; a place's details are asked once, whenever.
//!
//! ```text
//! Places ─┬─ asks ─ each point's search per term, short of its depth since the scan began; the details
//!         │         of each place a whole search names, none held ─▶ the host buys them
//!         └─ again, until none is lacking: whether a page is behind one is known once it is answered
//! Maps pack ─ asks ─ each point's SERP per term, to its depth, each place described in it
//! ```
use std::{collections::BTreeSet, time::UNIX_EPOCH};

use eyre::{Result, WrapErr, bail, eyre};
use gmaps_scan_core::{
	Ask,
	scan::{Answer, Cells, MASK, PAGE, Place, Read, Setup, Source},
};

use crate::{
	poi,
	work::{Kind, Work},
};

/// What a run of `setup` buys next.
pub fn asks(setup: &Setup, work: &Work) -> Result<Vec<Lacking>> {
	let (cells, mut lacking) = walk(setup, work)?;
	if let Source::MapsPack { .. } = setup.source {
		return Ok(lacking);
	}
	for id in named(setup, &cells) {
		let ask = Ask::details(id);
		if work.answer(&ask)?.is_none() {
			lacking.push(Lacking { ask, cell: None });
		}
	}
	Ok(lacking)
}

/// One request a scan lacks, and the cell it answers: none for a place's details.
#[derive(Clone, Debug, PartialEq)]
pub struct Lacking {
	pub ask: Ask,
	/// (term, point), by [`Setup::terms`] and [`Setup::points`]' index.
	pub cell: Option<(usize, usize)>,
}

/// Each search of `setup` whole since the scan began.
pub fn cells(setup: &Setup, work: &Work) -> Result<Cells> {
	Ok(walk(setup, work)?.0)
}

/// What `setup` holds: each search whole since the scan began, and the details held of the places they name.
pub fn read(setup: &Setup, work: &Work) -> Result<Read> {
	let cells = cells(setup, work)?;
	Ok(Read {
		setup: setup.clone(),
		places: places(setup, &cells, work)?,
		cells,
	})
}

/// The details held of every place `cells` name: a scan's cells as its host kept them, whenever.
pub fn places(setup: &Setup, cells: &Cells, work: &Work) -> Result<Vec<Place>> {
	if let Source::MapsPack { .. } = setup.source {
		return described(setup, cells, work);
	}
	let mut out = Vec::new();
	for id in named(setup, cells) {
		if let Some((answer, _)) = work.answer(&Ask::details(id))? {
			out.push(place(&answer).wrap_err_with(|| format!("the details held of {id}"))?);
		}
	}
	Ok(out)
}

/// Per term, per point, its answer when whole since the scan began; and the next page of every search
/// that is not.
fn walk(setup: &Setup, work: &Work) -> Result<(Cells, Vec<Lacking>)> {
	setup.check()?;
	let (points, pages) = (setup.points(), usize::from(setup.depth.div_euclid(PAGE)));
	let mut lacking = Vec::new();
	let mut cells = vec![vec![None; points.len()]; setup.terms.len()];
	for (t, term) in setup.terms.iter().enumerate() {
		for p in setup.on() {
			if let Source::MapsPack { .. } = setup.source {
				let ask = serp(setup, term, points[p].at);
				match work.answer(&ask)?.filter(|(_, at)| work.fresh(*at)) {
					Some((answer, at)) => {
						cells[t][p] = Some(Answer {
							ids: pack(&answer)?.into_iter().map(|(id, _)| id).collect(),
							fetched_s: at.duration_since(UNIX_EPOCH).wrap_err("fetched before 1970")?.as_secs(),
						});
					}
					None => lacking.push(Lacking { ask, cell: Some((t, p)) }),
				}
				continue;
			}
			let s = poi::search_text(work, &setup.body(term, points[p].at), None, MASK, pages, Kind::Ordering)?;
			let fresh = s.fresh();
			if fresh == pages || (fresh > 0 && !s.pages[fresh - 1].more) {
				let first = s.pages[0].at.duration_since(UNIX_EPOCH).wrap_err("fetched before 1970")?.as_secs();
				cells[t][p] = Some(Answer {
					ids: s.pages[..fresh].iter().flat_map(|pg| pg.hits.iter().map(|(id, _)| id.clone())).collect(),
					fetched_s: first,
				});
			} else {
				let ask = s.after(fresh).ok_or_else(|| eyre!("{term:?} at point {p} is short of its depth with no page behind it"))?.clone();
				lacking.push(Lacking { ask, cell: Some((t, p)) });
			}
		}
	}
	Ok((cells, lacking))
}

fn serp(setup: &Setup, term: &str, at: [f64; 2]) -> Ask {
	Ask::Serp {
		body: setup.body(term, at).to_string(),
	}
}

/// Every place the SERPs of `cells` name, as the latest describes it.
fn described(setup: &Setup, cells: &Cells, work: &Work) -> Result<Vec<Place>> {
	let points = setup.points();
	let mut out: Vec<(Place, u64)> = Vec::new();
	for (t, term) in setup.terms.iter().enumerate() {
		for (p, cell) in cells[t].iter().enumerate() {
			let Some(cell) = cell else { continue };
			let (answer, _) = work
				.answer(&serp(setup, term, points[p].at))?
				.ok_or_else(|| eyre!("{term:?} at point {p} is a cell whose SERP is not held"))?;
			for (_, place) in pack(&answer)? {
				match out.iter_mut().find(|(o, _)| o.id == place.id) {
					Some((o, at)) if *at < cell.fetched_s => (*o, *at) = (place, cell.fetched_s),
					Some(_) => {}
					None => out.push((place, cell.fetched_s)),
				}
			}
		}
	}
	Ok(out.into_iter().map(|(p, _)| p).collect())
}

/// A Maps SERP's organic places in its order: Places' id, else `cid:` and Google's CID where Maps gives
/// it none; each as its item describes it.
fn pack(answer: &serde_json::Value) -> Result<Vec<(String, Place)>> {
	let task = &answer["tasks"][0];
	if task["status_code"] != 20000 {
		bail!("a SERP held is a refusal, which is never kept: {} {}", task["status_code"], task["status_message"]);
	}
	let items = match &task["result"][0]["items"] {
		serde_json::Value::Null => return Ok(Vec::new()), // Maps found nothing there
		items => items.as_array().ok_or_else(|| eyre!("a SERP's items are not a list: {items}"))?,
	};
	let mut organic: Vec<&serde_json::Value> = items.iter().filter(|i| i["type"] == "maps_search").collect();
	organic.sort_by_key(|i| i["rank_group"].as_u64());
	organic
		.into_iter()
		.map(|i| {
			let id = match (i["place_id"].as_str(), i["cid"].as_str()) {
				(Some(id), _) => id.to_owned(),
				(None, Some(cid)) => format!("cid:{cid}"),
				(None, None) => bail!("a SERP item names no place: {i}"),
			};
			let place = Place {
				id: id.clone(),
				name: i["title"].as_str().ok_or_else(|| eyre!("{id} has no title: {i}"))?.to_owned(),
				at: [
					i["latitude"].as_f64().ok_or_else(|| eyre!("{id} has no latitude: {i}"))?,
					i["longitude"].as_f64().ok_or_else(|| eyre!("{id} has no longitude: {i}"))?,
				],
				rating: i["rating"]["value"].as_f64(),
				reviews: match &i["rating"]["votes_count"] {
					serde_json::Value::Null => 0, // Maps gives no count where nobody reviewed it
					n => u32::try_from(n.as_u64().ok_or_else(|| eyre!("{id}'s review count is {n}"))?)?,
				},
				category: i["category"].as_str().map(str::to_owned),
				status: None,
			};
			Ok((id, place))
		})
		.collect()
}

/// Every place the answers name, to the depth.
fn named<'a>(setup: &Setup, cells: &'a Cells) -> BTreeSet<&'a str> {
	cells
		.iter()
		.flatten()
		.flatten()
		.flat_map(|a| a.ids.iter().take(usize::from(setup.depth)).map(String::as_str))
		.collect()
}

/// A Place Details answer at [`DETAILS_MASK`](gmaps_scan_core::scan::DETAILS_MASK).
fn place(p: &serde_json::Value) -> Result<Place> {
	let text = |v: &serde_json::Value| v["text"].as_str().map(str::to_owned);
	let id = p["id"].as_str().ok_or_else(|| eyre!("no id: {p}"))?;
	Ok(Place {
		id: id.to_owned(),
		name: text(&p["displayName"]).ok_or_else(|| eyre!("{id} has no name: {p}"))?,
		at: [
			p["location"]["latitude"].as_f64().ok_or_else(|| eyre!("{id} has no location: {p}"))?,
			p["location"]["longitude"].as_f64().ok_or_else(|| eyre!("{id} has no location: {p}"))?,
		],
		rating: p["rating"].as_f64(),
		reviews: match p.get("userRatingCount") {
			None => 0, // Places leaves the count out where nobody reviewed it
			Some(n) => u32::try_from(n.as_u64().ok_or_else(|| eyre!("{id}'s review count is {n}"))?)?,
		},
		category: text(&p["primaryTypeDisplayName"]),
		status: p["businessStatus"].as_str().map(str::to_owned),
	})
}
