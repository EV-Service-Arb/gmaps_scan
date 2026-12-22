//! A scan out of what the work dir's [`Held`] holds since it began ([`Work::since`]): what a run of it
//! buys next, and what it reads. A scan asks every ordering again, so what it is read from is only ever
//! its own; a place is described once, whenever, by a listing that described it or by its own ask.
//!
//! ```text
//! listing ─ asks ─ each point's listing per term, to its depth, since the scan began; each place a whole
//!          │       listing names that nothing describes ─▶ the host buys them
//!          └─ again, until none is lacking
//! Maps pack ─ asks ─ each point's pack per term, to its depth, each place described in it
//! answers ─ asks ─ each point's answer per term (a country engine's one point), read for who it names
//! ```
//!
//! [`Held`]: crate::Held
use std::{collections::BTreeMap, time::UNIX_EPOCH};

use eyre::{Result, WrapErr};
use gmaps_scan_core::{
	Ask, Key, Listee, Place,
	ai::Said,
	pack::Pack,
	scan::{Answer, Cells, Read, Setup, Source},
};

use crate::{
	poi,
	work::{Kind, Work, covers},
};

/// What a run of `setup` buys next.
pub fn asks(setup: &Setup, work: &Work) -> Result<Vec<Lacking>> {
	let (cells, mut lacking, described) = walk(setup, work)?;
	if let Source::MapsPack { .. } | Source::Answers { .. } = setup.source {
		return Ok(lacking);
	}
	for (id, at) in named(setup, &cells) {
		if !described.contains_key(id) && work.answer(&Key::Place { id: id.to_owned() })?.is_none() {
			let ask = Ask::Place {
				id: id.to_owned(),
				at,
				language: setup.language.clone(),
			};
			lacking.push(Lacking { ask, cell: None });
		}
	}
	Ok(lacking)
}

/// One ask a scan lacks, and the cell it answers: none for a place.
#[derive(Clone, Debug, PartialEq)]
pub struct Lacking {
	pub ask: Ask,
	/// (term, point), by [`Setup::terms`] and [`Setup::points`]' index.
	pub cell: Option<(usize, usize)>,
}

/// Each ordering of `setup` whole since the scan began.
pub fn cells(setup: &Setup, work: &Work) -> Result<Cells> {
	Ok(walk(setup, work)?.0)
}

/// What `setup` holds: each ordering whole since the scan began, and the places they name described.
pub fn read(setup: &Setup, work: &Work) -> Result<Read> {
	let (cells, _, described) = walk(setup, work)?;
	Ok(Read {
		setup: setup.clone(),
		places: match setup.source {
			Source::Answers { .. } => Vec::new(), // an answer describes no place; who it names is the setup's
			Source::Listing | Source::MapsPack { .. } => places(setup, &cells, described, work)?,
		},
		cells,
	})
}

/// Every place `cells` name that is described: its own ask's answer, else the latest listing's.
fn places(setup: &Setup, cells: &Cells, mut described: BTreeMap<String, (Place, u64)>, work: &Work) -> Result<Vec<Place>> {
	let mut out = Vec::new();
	for (id, _) in named(setup, cells) {
		match work.answer(&Key::Place { id: id.to_owned() })? {
			Some((answer, _)) => out.push(serde_json::from_value(answer).wrap_err_with(|| format!("the place held as {id} is not one"))?),
			None => out.extend(described.remove(id).map(|(p, _)| p)),
		}
	}
	Ok(out)
}

/// Per term, per point, its answer when whole since the scan began; the ask of every one that is not; and
/// each place a whole one describes, as the latest does.
fn walk(setup: &Setup, work: &Work) -> Result<(Cells, Vec<Lacking>, BTreeMap<String, (Place, u64)>)> {
	setup.check()?;
	let points = setup.points();
	let mut lacking = Vec::new();
	let mut cells = vec![vec![None; points.len()]; setup.terms.len()];
	let tracked = setup.tracked();
	let mut described: BTreeMap<String, (Place, u64)> = BTreeMap::new();
	let mut describe = |place: Place, at: u64| match described.get(&place.id) {
		Some((_, then)) if *then >= at => {}
		_ => {
			described.insert(place.id.clone(), (place, at));
		}
	};
	for t in 0..setup.terms.len() {
		for p in setup.on() {
			let ask = setup.ask(t, points[p].at);
			let held = match &ask {
				Ask::Pack(_) => work
					.answer(&ask.key())?
					.filter(|(_, at)| work.fresh(*at))
					.map(|(answer, at)| -> Result<_> {
						let pack: Pack = serde_json::from_value(answer).wrap_err("a Maps pack held is not one")?;
						Ok((pack.places.into_iter().map(Listee::Place).collect::<Vec<_>>(), Vec::new(), at))
					})
					.transpose()?,
				Ask::Listing { listing, depth, fields, .. } => poi::Read::of(work, &Key::Listing(listing.clone()), Kind::Ordering)?
					.filter(|r| r.fresh && covers(&r.listed, *depth, *fields))
					.map(|r| (r.listed.places, Vec::new(), r.at)),
				Ask::Answer(a) => work
					.answer(&ask.key())?
					.filter(|(_, at)| work.fresh(*at))
					.map(|(answer, at)| -> Result<_> {
						let said: Said = serde_json::from_value(answer).wrap_err("an AI answer held is not one")?;
						Ok((said.order(&a.prompt, &tracked).into_iter().map(Listee::Id).collect::<Vec<_>>(), said.cited, at))
					})
					.transpose()?,
				Ask::Place { .. } | Ask::Keywords(_) => unreachable!("a cell asks a listing, a pack or an answer"),
			};
			let Some((listees, cited, at)) = held else {
				lacking.push(Lacking { ask, cell: Some((t, p)) });
				continue;
			};
			let fetched_s = at.duration_since(UNIX_EPOCH).wrap_err("fetched before 1970")?.as_secs();
			cells[t][p] = Some(Answer {
				ids: listees.iter().map(|l| l.id().to_owned()).collect(),
				fetched_s,
				cited,
			});
			for l in listees.into_iter().take(usize::from(setup.depth)) {
				if let Listee::Place(place) = l {
					describe(place, fetched_s);
				}
			}
		}
	}
	Ok((cells, lacking, described))
}

/// Every place the answers name, to the depth, each with the first point it is named at.
fn named<'a>(setup: &Setup, cells: &'a Cells) -> BTreeMap<&'a str, [f64; 2]> {
	let points = setup.points();
	let mut out = BTreeMap::new();
	for term in cells {
		for (p, a) in term.iter().enumerate() {
			for id in a.iter().flat_map(|a| a.ids.iter().take(usize::from(setup.depth))) {
				out.entry(id.as_str()).or_insert(points[p].at);
			}
		}
	}
	out
}
