//! The orderings held, turned into choice sets: who was in each, who could have been and was not, and each
//! as it was described nearest to when it was asked. Every entrant reads the same ones: who *could* have been
//! returned is a property of the search, not of the model that scores it.
use std::{
	collections::{HashMap, HashSet},
	time::{Duration, SystemTime},
};

use eyre::{Result, ensure};
use gmaps_scan_core::{
	Place, Status,
	rank::{Feats, km},
};
use gmaps_scan_sources::{Evidence, Region};
use indexmap::{IndexMap, IndexSet};

/// Only the top few slots are a decision; nobody's choice turns on rank 18 against 19. The
/// denominator still runs over the whole choice set — the losers are what identify a model.
pub const K: usize = 5;
/// Judgment: what an ordering of Google Maps' own list counts for, against one of the Places API's. Both
/// are read as one ranking seen through noise; Maps' is the one a customer sees.
const MAPS: f64 = 2.;
/// A business absent from a search is absent for four reasons and only one of them is "weak": past
/// the page cap (informative), outside the search area (a filter, not a ranking), irrelevant to the
/// term, or deduped. So the choice set is what the *same term* returned anywhere — asking why a
/// plumber did not appear in car-wash results collapses the fit to all-zero — intersected with what this
/// search could reach. For a searcher that is `REACH` times the furthest result they did get,
/// which is self-calibrating and needs no magic radius; for a tile it is the tile.
const REACH: f64 = 1.5;
/// Orderings asked from one square this wide share competitors and geometry, so they are one piece of
/// evidence: held out together, resampled together. Wide enough for a city's tile and a neighbour of it.
pub(crate) const BLOCK_KM: f64 = 3.;
const KM_PER_DEG: f64 = 111.32;

/// Every choice set held.
pub struct Corpus {
	described: Vec<Place>,
	sets: Vec<Set>,
	ledger: IndexMap<&'static str, Tally>,
}
impl Corpus {
	pub fn try_new(e: Evidence) -> Result<Self> {
		let mut told: IndexMap<String, Vec<(SystemTime, usize)>> = IndexMap::new();
		for (i, (p, at)) in e.described.iter().enumerate() {
			told.entry(p.id.clone()).or_default().push((*at, i));
		}
		let described: Vec<Place> = e.described.into_iter().map(|(p, _)| p).collect();
		// one shut at the time was no candidate, and one nothing describes cannot be scored
		let as_of = |id: &str, at: SystemTime| -> Option<usize> {
			let (_, i) = *told.get(id)?.iter().min_by_key(|(t, _)| apart(*t, at))?;
			(!matches!(described[i].status, Some(Status::ClosedTemporarily | Status::ClosedPermanently))).then_some(i)
		};
		let rated: Vec<f64> = told
			.values()
			.filter_map(|versions| described[versions.iter().max_by_key(|(t, _)| *t).expect("kept with a version").1].rating)
			.collect();
		ensure!(!rated.is_empty(), "no competitor carries a rating, so there is nothing to shrink towards");
		let mu = rated.iter().sum::<f64>() / rated.len() as f64;
		let mut pool: HashMap<&str, IndexSet<&str>> = HashMap::new();
		for o in &e.observed {
			pool.entry(&o.ranking.term).or_default().extend(o.ranking.ids.iter().map(String::as_str));
		}

		let mut ledger = IndexMap::from([("maps", Tally::default()), ("places", Tally::default())]);
		let mut sets = Vec::new();
		for o in &e.observed {
			let (r, tally) = (&o.ranking, &mut ledger[if o.by_maps { "maps" } else { "places" }]);
			let mut in_it: HashSet<&str> = HashSet::new();
			let mut idx: Vec<usize> = r.ids.iter().filter(|id| in_it.insert(id)).filter_map(|id| as_of(id, o.at)).collect();
			let ranked = idx.len();
			if ranked < 2 {
				tally.unknown += 1;
				continue;
			}
			let far = match r.from {
				Region::Tile(_) => 0.,
				Region::Point(at) => idx.iter().map(|&i| km(at, described[i].at)).fold(0., f64::max),
			};
			idx.extend(
				pool[r.term.as_str()]
					.iter()
					.filter(|id| !in_it.contains(*id))
					.filter_map(|id| as_of(id, o.at))
					.filter(|&i| match r.from {
						Region::Tile(b) => b.contains(described[i].at),
						Region::Point(at) => km(at, described[i].at) <= REACH * far,
					}),
			);
			match r.from {
				Region::Tile(_) => tally.tiles += 1,
				Region::Point(_) => tally.searchers += 1,
			}
			let towns: Vec<String> = idx.iter().filter_map(|&i| town(described[i].address.as_deref()?)).collect();
			sets.push(Set {
				term: r.term.clone(),
				from: r.from,
				by_maps: o.by_maps,
				feats: Feats::try_new(mu, &towns)?,
				idx,
				ranked,
			});
		}
		ensure!(!sets.is_empty(), "no ordering held names two businesses anything describes");
		Ok(Self { described, sets, ledger })
	}

	pub fn orderings(&self) -> Vec<Ordering<'_>> {
		self.sets
			.iter()
			.map(|s| Ordering {
				term: &s.term,
				from: s.from,
				by_maps: s.by_maps,
				feats: &s.feats,
				biz: s.idx.iter().map(|&i| &self.described[i]).collect(),
				ranked: s.ranked,
			})
			.collect()
	}

	/// What became of every ordering held, by whose list it is.
	pub fn stats(&self) -> IndexMap<String, String> {
		self.ledger.iter().map(|(source, t)| (format!("held_{source}"), t.to_string())).collect()
	}
}

/// One choice set. The first `ranked` are in the order Google returned them; the rest it could have
/// returned and did not, which is what identifies anything at all.
///
/// Whole places rather than feature vectors: a strategy that cannot choose its own features is a
/// coefficient set wearing a trait.
#[derive(Clone, Debug)]
pub struct Ordering<'a> {
	pub term: &'a str,
	pub from: Region,
	pub by_maps: bool,
	pub feats: &'a Feats,
	pub biz: Vec<&'a Place>,
	pub ranked: usize,
}
impl Ordering<'_> {
	/// Where the searcher stood; nobody stands in a tile.
	pub fn searcher(&self) -> Option<[f64; 2]> {
		match self.from {
			Region::Tile(_) => None,
			Region::Point(at) => Some(at),
		}
	}

	/// The [`BLOCK_KM`] square it was asked from.
	pub(crate) fn block(&self) -> [i64; 2] {
		let at = self.from.centre();
		let row = (at[0] * KM_PER_DEG / BLOCK_KM).floor();
		// one width of longitude for the whole row, or its squares would not line up
		let wide = KM_PER_DEG * (row * BLOCK_KM / KM_PER_DEG).to_radians().cos();
		[row as i64, (at[1] * wide / BLOCK_KM).floor() as i64]
	}

	/// What it counts for, in a fit and in the table alike.
	pub fn weight(&self) -> f64 {
		if self.by_maps { MAPS } else { 1. }
	}

	/// How badly `score`, one per business, explains the order, and its derivative by each score: the
	/// Plackett–Luce negative log-likelihood over the top [`K`], as a share of what scoring everyone the
	/// same loses. 1 explains nothing, and a long list weighs what a short one does.
	///
	/// ```text
	/// Σ_{k<K} [ logsumexp{ score_j : j not yet placed } − score_(k) ]  /  Σ_{k<K} ln |not yet placed|
	/// ```
	pub fn loss(&self, score: &[f64]) -> (f64, Vec<f64>) {
		assert_eq!(score.len(), self.biz.len(), "one score per business");
		let (mut loss, mut chance, mut by) = (0., 0., vec![0.; score.len()]);
		for k in 0..self.ranked.min(K) {
			let risk = &score[k..];
			let hi = risk.iter().copied().fold(f64::NEG_INFINITY, f64::max);
			let lse = hi + risk.iter().map(|v| (v - hi).exp()).sum::<f64>().ln();
			loss += lse - score[k];
			chance += (risk.len() as f64).ln();
			for (d, s) in by[k..].iter_mut().zip(risk) {
				*d += (s - lse).exp();
			}
			by[k] -= 1.;
		}
		(loss / chance, by.into_iter().map(|d| d / chance).collect())
	}

	/// Share of Google's top three that `score` puts in its own, those it ties sharing the places left
	/// alike. None where three or fewer could have been returned: nothing is left out of the three.
	pub fn top3(&self, score: &[f64]) -> Option<f64> {
		if self.ranked < 3 || self.biz.len() == 3 {
			return None;
		}
		let taken = |s: f64| {
			let above = score.iter().filter(|o| **o > s).count() as f64;
			let tied = score.iter().filter(|o| **o == s).count() as f64;
			((3. - above) / tied).clamp(0., 1.)
		};
		Some(score[..3].iter().map(|&s| taken(s)).sum::<f64>() / 3.)
	}
}

/// One choice set, as positions into [`Corpus::described`] with the ranked ones first and in order.
struct Set {
	term: String,
	from: Region,
	by_maps: bool,
	/// In the context of its own candidates' towns, as a study's is of its communes.
	feats: Feats,
	idx: Vec<usize>,
	ranked: usize,
}

#[derive(Default)]
struct Tally {
	/// Read, asked of a tile.
	tiles: usize,
	/// Read, asked from where a searcher stands: what identifies distance.
	searchers: usize,
	/// Fewer than two of its businesses are described, open, by anything held.
	unknown: usize,
}
impl std::fmt::Display for Tally {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		let Self { tiles, searchers, unknown } = self;
		write!(
			f,
			"{} orderings: {tiles} of a tile and {searchers} from a searcher read, {unknown} naming under two known businesses",
			tiles + searchers + unknown
		)
	}
}

fn apart(a: SystemTime, b: SystemTime) -> Duration {
	a.duration_since(b).unwrap_or_else(|e| e.duration())
}

/// The town a postal address names: what is beside the postal code, or before it where that is a state's
/// letters ("63100 Clermont-Ferrand"; "West Nyack, NY 10994"). None where it carries no code.
fn town(address: &str) -> Option<String> {
	let digit = |c: char| c.is_ascii_digit();
	let parts: Vec<&str> = address.split(',').collect();
	let named = |i: usize| parts[i].split_whitespace().filter(|w| !w.contains(digit)).collect::<Vec<_>>().join(" ");
	let code = parts.iter().rposition(|p| p.contains(digit))?;
	let at = if named(code).chars().count() > 3 { code } else { code.checked_sub(1)? };
	(at > 0).then(|| named(at))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_town_is_read_off_either_countrys_address() {
		assert_eq!(town("4 Rue de Salers, 63100 Clermont-Ferrand").as_deref(), Some("Clermont-Ferrand"));
		assert_eq!(town("4 Rue de Salers, 63100 Clermont-Ferrand, France").as_deref(), Some("Clermont-Ferrand"));
		assert_eq!(town("250 W Nyack Rd #200, West Nyack, NY 10994, USA").as_deref(), Some("West Nyack"));
		assert_eq!(town("4 Rue de Salers"), None, "a street is no town");
	}
}
