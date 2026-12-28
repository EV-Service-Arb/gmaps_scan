//! Estimating the linear model from the orderings held.
//!
//! Adam over [`Ordering::loss`]. Offline and slow-ish by design: it runs once, its output is a table of
//! five numbers, and those numbers are pasted into `rank::COEF` and committed.
use std::collections::HashSet;

use eyre::{Result, ensure};
use gmaps_scan_core::rank::{self, Biz, DIST, N, NAMES};
use indexmap::IndexMap;

use crate::{Corpus, FOLDS, K, Ordering, corpus::BLOCK_KM};

const STEPS: usize = 2000;
const LR: f64 = 0.02;
/// The loss is convex, so a gradient this flat is its bottom.
const FLAT: f64 = 1e-6;

pub struct Fit {
	pub coef: [f64; N],
	/// In sample, of 1 where counting everyone the same explains as much.
	pub loss: f64,
	stats: IndexMap<String, String>,
	/// searcher→business over everything returned to one, km; none where no ordering has one.
	reach: Option<(f64, f64)>,
	/// Blocks a searcher stood in.
	stood: usize,
}
impl Fit {
	/// Each coefficient, and what the loss gains when that feature is refitted out.
	pub fn stats(&self) -> IndexMap<String, String> {
		self.stats.clone()
	}

	/// A catchment the data never observed is extrapolation, and a coefficient that says distance
	/// helps is a data problem. Both are cheap to check and neither is recoverable.
	pub fn check(&self) -> Result<()> {
		let Some((near, far)) = self.reach else {
			eyre::bail!("no ordering held was asked from where a searcher stands, so nothing says how strength falls with distance: a scan's do")
		};
		ensure!(
			self.stood >= FOLDS,
			"every ordering asked from where a searcher stands is of {} blocks of {BLOCK_KM} km: how strength falls with distance there says nothing of elsewhere, and the table cannot hold it out of {FOLDS} folds",
			self.stood
		);
		ensure!(self.coef[DIST] < 0., "distance coefficient is {:+.4}: the fit says further away ranks higher", self.coef[DIST]);
		let lambda = -1. / self.coef[DIST];
		ensure!(
			(near..=far).contains(&lambda),
			"implied catchment {lambda:.2} km falls outside the {near:.2}..{far:.2} km observed — nothing identifies it there"
		);
		Ok(())
	}
}

impl From<&Corpus> for Fit {
	fn from(corpus: &Corpus) -> Self {
		let all = corpus.orderings();
		let of: Vec<&Ordering> = all.iter().collect();
		let read = Read::of(&of);
		let (coef, loss) = read.adam([true; N]);
		let sizes = || all.iter().map(|o| o.biz.len());
		let reach = all
			.iter()
			.zip(&read.x)
			.filter(|(o, _)| o.searcher().is_some())
			.flat_map(|(o, x)| x[..o.ranked].iter().map(|x| x[DIST]))
			.fold(None, |r: Option<(f64, f64)>, km| Some(r.map_or((km, km), |(lo, hi)| (lo.min(km), hi.max(km)))));

		let stood = all.iter().filter(|o| o.searcher().is_some()).map(Ordering::block).collect::<HashSet<_>>().len();

		let mut stats = corpus.stats();
		stats.insert(
			"choice_set".to_owned(),
			format!(
				"{}..{} places, top {K} scored",
				sizes().min().expect("a corpus holds an ordering"),
				sizes().max().expect("a corpus holds an ordering")
			),
		);
		stats.insert("loss".to_owned(), format!("{loss:.4} of chance"));
		for i in 0..N {
			let mut on = [true; N];
			on[i] = false;
			stats.insert(NAMES[i].to_owned(), format!("{:+.4}   {:+.4} loss if dropped", coef[i], read.adam(on).1 - loss));
		}
		stats.insert(
			"catchment_km".to_owned(),
			match reach {
				Some((lo, hi)) => format!(
					"{:.2} (linked: {:.2}), over {lo:.2}..{hi:.2} observed from {stood} blocks",
					-1. / coef[DIST],
					rank::LAMBDA_M / 1000.
				),
				None => "unobserved: no ordering was asked from where a searcher stands".to_owned(),
			},
		);
		Self { coef, loss, stats, reach, stood }
	}
}

/// Orderings as the linear model reads them: a feature vector per business.
pub(crate) struct Read<'a> {
	of: &'a [&'a Ordering<'a>],
	x: Vec<Vec<[f64; N]>>,
}
impl<'a> Read<'a> {
	pub(crate) fn of(of: &'a [&'a Ordering<'a>]) -> Self {
		Self {
			of,
			x: of.iter().map(|o| features(o)).collect(),
		}
	}

	/// Full-batch Adam. Five parameters over a few hundred orderings — batching would buy noise, and
	/// the whole run is seconds. `on` masks a feature out by leaving it at the zero init.
	pub(crate) fn adam(&self, on: [bool; N]) -> ([f64; N], f64) {
		let (mut c, mut m, mut v) = ([0.; N], [0.; N], [0.; N]);
		let steps = match on.iter().any(|&b| b) {
			true => STEPS,
			false => 0,
		};
		for t in 1..=steps {
			let (_, g) = self.loss(&c);
			if (0..N).filter(|&i| on[i]).all(|i| g[i].abs() < FLAT) {
				break;
			}
			for i in (0..N).filter(|&i| on[i]) {
				m[i] = 0.9 * m[i] + 0.1 * g[i];
				v[i] = 0.999 * v[i] + 0.001 * g[i] * g[i];
				let (mh, vh) = (m[i] / (1. - 0.9f64.powi(t as i32)), v[i] / (1. - 0.999f64.powi(t as i32)));
				c[i] -= LR * mh / (vh.sqrt() + 1e-8);
			}
		}
		(c, self.loss(&c).0)
	}

	/// The mean loss, each ordering at its weight, and its gradient.
	fn loss(&self, coef: &[f64; N]) -> (f64, [f64; N]) {
		let (mut loss, mut grad, mut weight) = (0., [0.; N], 0.);
		for (o, x) in self.of.iter().zip(&self.x) {
			let (l, by) = o.loss(&x.iter().map(|x| score(coef, x)).collect::<Vec<_>>());
			loss += o.weight() * l;
			weight += o.weight();
			for (d, x) in by.iter().zip(x) {
				for (g, x) in grad.iter_mut().zip(x) {
					*g += o.weight() * d * x;
				}
			}
		}
		(loss / weight, grad.map(|g| g / weight))
	}
}

pub(crate) fn features(o: &Ordering) -> Vec<[f64; N]> {
	o.biz.iter().map(|b| o.feats.at(&Biz::from(*b), o.term, o.searcher())).collect()
}

pub(crate) fn score(coef: &[f64; N], x: &[f64; N]) -> f64 {
	coef.iter().zip(x).map(|(c, x)| c * x).sum()
}

#[cfg(test)]
mod tests {
	use gmaps_scan_core::{Feats, Place, Profile};
	use gmaps_scan_sources::Region;

	use super::*;

	/// A wrong derivative produces plausible, confidently wrong coefficients, and nothing downstream would
	/// notice.
	#[test]
	fn the_gradient_is_the_derivative_of_the_loss() {
		let feats = Feats::try_new(4.2, &["Clermont".to_owned()]).unwrap();
		let places: Vec<Place> = (0..9)
			.map(|i| Place {
				id: format!("p{i}"),
				name: ["Plomberie", "Plombier Clermont", "Sanitaire"][i % 3].to_owned(),
				at: [45.75 + i as f64 * 0.01, 3.08],
				address: None,
				rating: Some(3. + (i % 5) as f64 * 0.4),
				reviews: (i * i) as u32,
				website: None,
				phone: None,
				status: None,
				kind: None,
				profile: Profile::default(),
			})
			.collect();
		let all: Vec<Ordering> = (2..7)
			.map(|ranked| Ordering {
				term: "plombier",
				from: Region::Point([45.76, 3.09]),
				by_maps: ranked % 2 == 0,
				feats: &feats,
				biz: places.iter().cycle().skip(ranked).take(places.len()).collect(),
				ranked,
			})
			.collect();
		let of: Vec<&Ordering> = all.iter().collect();
		let read = Read::of(&of);
		let at = [0.31, -0.22, 0.74, 0.15, -0.11];
		let (_, g) = read.loss(&at);
		let h = 1e-6;
		for i in 0..N {
			let (mut lo, mut hi) = (at, at);
			lo[i] -= h;
			hi[i] += h;
			let central = (read.loss(&hi).0 - read.loss(&lo).0) / (2. * h);
			assert!((g[i] - central).abs() < 1e-6, "{}: analytic {} against finite {central}", NAMES[i], g[i]);
		}
	}
}
