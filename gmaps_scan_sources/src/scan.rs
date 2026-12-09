//! A scan out of what the work dir's [`Held`] holds since it began ([`Work::since`]): what a run of it
//! buys next, and what it reads. A scan asks every answer again, so what it is read from is only ever
//! its own; a place's details are asked once, whenever.
//!
//! ```text
//! Places ─┬─ asks ─ each point's search per term, short of its depth since the scan began; the details
//!         │         of each place a whole search names, none held ─▶ the host buys them
//!         └─ again, until none is lacking: whether a page is behind one is known once it is answered
//! Maps pack ─ asks ─ each point's pack per term, to its depth, each place described in it
//! ```
use std::{collections::BTreeSet, time::UNIX_EPOCH};

use eyre::{Result, WrapErr, eyre};
use gmaps_scan_core::{
	Ask,
	scan::{Answer, Cells, MASK, PAGE, Place, Read, Setup, Source},
	pack::{Pack, PackAt},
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
			if let Some(ask) = pack(setup, term, points[p].at) {
				match work.answer(&ask)?.filter(|(_, at)| work.fresh(*at)) {
					Some((answer, at)) => {
						cells[t][p] = Some(Answer {
							ids: listed(answer)?.places.into_iter().map(|p| p.id).collect(),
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

/// The Maps pack `term` at `at` asks, when `setup` reads the Maps pack.
fn pack(setup: &Setup, term: &str, at: [f64; 2]) -> Option<Ask> {
	let Source::MapsPack { zoom, device, language } = &setup.source else { return None };
	Some(Ask::Pack(PackAt {
		term: term.to_owned(),
		at,
		zoom: *zoom,
		device: *device,
		language: language.clone(),
		depth: setup.depth,
	}))
}

/// Every place the packs of `cells` name, as the latest describes it.
fn described(setup: &Setup, cells: &Cells, work: &Work) -> Result<Vec<Place>> {
	let points = setup.points();
	let mut out: Vec<(Place, u64)> = Vec::new();
	for (t, term) in setup.terms.iter().enumerate() {
		for (p, cell) in cells[t].iter().enumerate() {
			let Some(cell) = cell else { continue };
			let ask = pack(setup, term, points[p].at).expect("described only of a Maps pack scan");
			let (answer, _) = work.answer(&ask)?.ok_or_else(|| eyre!("{term:?} at point {p} is a cell whose pack is not held"))?;
			for place in listed(answer)?.places {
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

fn listed(answer: serde_json::Value) -> Result<Pack> {
	serde_json::from_value(answer).wrap_err("a Maps pack held is not one")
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
