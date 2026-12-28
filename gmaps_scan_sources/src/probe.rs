//! Asking Google the study's own question, from where a searcher would stand.
//!
//! The inventory sweep restricts to a tile, which no searcher stands in — so it says nothing about how
//! far a customer will look. The probe lists near a node instead, and that is the only observation that
//! identifies the distance coefficient.
//!
//! Ids only: every attribute joins by id from the inventory already fetched.
use std::time::SystemTime;

use eyre::Result;
use gmaps_scan_core::{Around, Ask, DEPTH_STEP, Fields, HeldOut, Key, Listing, Node};

use crate::{
	poi::{self, Ranking},
	work::{Kind, Work, covers},
};

/// One step of the list. The partial likelihood scores the top 5 and the list's own tail is the
/// denominator, so a deeper read lengthens a list nobody's choice turns on.
const DEPTH: u8 = DEPTH_STEP;

/// The request plan: one listing per (node, term). Pure, so the fit can look each one up without a key.
pub fn plan(nodes: &[Node], terms: &[String], radius_m: f64, language: &str) -> Vec<Ask> {
	let mut out = Vec::with_capacity(nodes.len() * terms.len());
	for node in nodes {
		for term in terms {
			out.push(Ask::Listing {
				listing: Listing {
					term: term.clone(),
					around: Around::Near { at: node.at, radius_m },
					language: language.to_owned(),
				},
				depth: DEPTH,
				fields: Fields::Ids,
				node: Some(*node),
			});
		}
	}
	out
}

/// One listing of the plan, out of what is held.
pub enum Asked {
	/// Its ordering, possibly of nothing, and when it was fetched.
	Held(Ranking, SystemTime),
	/// What buying it asks.
	Lacking(Ask),
}

/// The plan, in its order, out of what the work dir's `Held` holds.
pub fn cached(work: &Work, plan: &[Ask]) -> Result<Vec<Asked>> {
	plan.iter()
		.map(|ask| {
			let Ask::Listing { listing, depth, fields, .. } = ask else {
				unreachable!("the probe plans listings")
			};
			Ok(
				match poi::Read::of(work, &Key::Listing(listing.clone()), Kind::Ordering)?.filter(|r| r.fresh && covers(&r.listed, *depth, *fields)) {
					Some(r) => Asked::Held(
						Ranking {
							from: listing.around.into(),
							term: listing.term.clone(),
							ids: r.listed.places.iter().take(usize::from(*depth)).map(|p| p.id().to_owned()).collect(),
						},
						r.at,
					),
					None => Asked::Lacking(ask.clone()),
				},
			)
		})
		.collect()
}

/// Of each node's `terms` listings in `asked`, the plan's own order, what is held.
pub fn held(asked: &[Asked], terms: usize) -> Vec<HeldOut> {
	asked
		.chunks(terms)
		.map(|node| {
			let mut h = poi::Held::default();
			for a in node {
				h.of(match a {
					Asked::Held(_, at) => Some(*at),
					Asked::Lacking(_) => None,
				});
			}
			h.out(terms)
		})
		.collect()
}

/// What of the plan has been answered, as orderings of something: a study that has never been
/// probed yields nothing, which is how a fit runs on the inventory sweep alone.
pub fn orderings(asked: Vec<Asked>) -> Vec<Ranking> {
	asked
		.into_iter()
		.filter_map(|a| match a {
			Asked::Held(r, _) if !r.ids.is_empty() => Some(r),
			_ => None,
		})
		.collect()
}
