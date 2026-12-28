//! Every entrant over the same held-out orderings, one score each.
use eyre::{Result, ensure};
use indexmap::IndexMap;

use crate::{Corpus, Linear, Ordering, Strategy, corpus::BLOCK_KM};

/// Five folds: a single 80/20 split leaves a test set too small to separate entrants, and leave-one-out
/// would refit once per block.
pub const FOLDS: usize = 5;
/// Shares of the training evidence the learning curve is read at.
const CURVE: [f64; 3] = [0.25, 0.5, 0.75];
const RESAMPLES: usize = 2000;

/// Every entrant's losses, held out.
pub struct League {
	entrants: IndexMap<String, Loss>,
	/// Of FITTED, at each share of [`CURVE`].
	curve: Vec<f64>,
	blocks: usize,
	ledger: IndexMap<String, String>,
}
impl League {
	pub fn run(corpus: &Corpus) -> Result<Self> {
		let all = corpus.orderings();
		let block: Vec<[i64; 2]> = all.iter().map(Ordering::block).collect();
		let fold = folds(&block)?;
		let score = |out: &[Out], of: &dyn Fn(&Ordering) -> bool| mean(all.iter().zip(out).filter(|(o, _)| of(o)).map(|(o, r)| (o.weight(), r.loss)));

		let flat = held_out(&Linear::flat(), &all, &fold, 1.)?;
		let mut entrants = IndexMap::new();
		for e in Linear::ladder() {
			let out = held_out(&e, &all, &fold, 1.)?;
			let apart: Vec<f64> = out.iter().zip(&flat).map(|(a, b)| a.loss - b.loss).collect();
			let vs = mean(all.iter().zip(&apart).map(|(o, d)| (o.weight(), *d))).expect("a corpus holds an ordering");
			entrants.insert(
				e.name().to_owned(),
				Loss {
					loss: score(&out, &|_| true).expect("a corpus holds an ordering"),
					vs_flat: (vs, interval(&all, &apart, &block)),
					by_source: [score(&out, &|o| o.by_maps), score(&out, &|o| !o.by_maps)],
					top3: mean(all.iter().zip(&out).filter_map(|(o, r)| Some((o.weight(), r.top3?)))),
				},
			);
		}
		let curve = CURVE
			.iter()
			.map(|&share| Ok(score(&held_out(&Linear::fitted(), &all, &fold, share)?, &|_| true).expect("a corpus holds an ordering")))
			.collect::<Result<_>>()?;
		Ok(Self {
			entrants,
			curve,
			blocks: block.iter().collect::<std::collections::HashSet<_>>().len(),
			ledger: corpus.stats(),
		})
	}

	pub fn stats(&self) -> IndexMap<String, String> {
		let mut m = self.ledger.clone();
		m.insert("folds".to_owned(), format!("{FOLDS}, over {} blocks of {BLOCK_KM} km", self.blocks));
		m.insert(
			"loss".to_owned(),
			"of 1 where counting everyone the same explains as much; Maps' orderings count double".to_owned(),
		);
		let some = |v: Option<f64>| v.map_or_else(|| "–".to_owned(), |v| format!("{v:.3}"));
		for (name, l) in &self.entrants {
			let (d, [lo, hi]) = l.vs_flat;
			m.insert(
				name.clone(),
				format!(
					"{:.3}   {d:+.3} [{lo:+.3}, {hi:+.3}] vs FLAT   maps {} places {}   top3 {}",
					l.loss,
					some(l.by_source[0]),
					some(l.by_source[1]),
					some(l.top3)
				),
			);
		}
		m.insert(
			"FITTED on less".to_owned(),
			CURVE.iter().zip(&self.curve).map(|(s, l)| format!("{:.0}% {l:.3}", s * 100.)).collect::<Vec<_>>().join("   "),
		);
		m
	}

	/// The map paints competitor weights this model produced. If counting every competitor the same
	/// may predict Google's own orderings as well, those weights are noise, and a table saying
	/// so in small print is a table that launders one.
	pub fn check(&self) -> Result<()> {
		let (d, [lo, hi]) = self["FITTED"].vs_flat;
		ensure!(
			hi < 0.,
			"FITTED's held-out loss is {d:+.3} [{lo:+.3}, {hi:+.3}] from FLAT's: the fitted weights the map is painted with may be noise"
		);
		Ok(())
	}
}

/// Held out, each ordering at its weight.
#[derive(Clone, Debug)]
pub struct Loss {
	/// [`Ordering::loss`]'s mean over Maps' orderings and the Places API's as one: what an entrant wins by.
	pub loss: f64,
	/// Its difference from FLAT's, and where 90 % of resamples of the blocks put that.
	pub vs_flat: (f64, [f64; 2]),
	/// The same mean over Maps' alone and the API's alone, for the eye: neither picks anything.
	pub by_source: [Option<f64>; 2],
	/// Share of the top 3 the model and Google agree on; none where no ordering has more than three to
	/// choose from.
	pub top3: Option<f64>,
}

impl std::ops::Index<&str> for League {
	type Output = Loss;

	fn index(&self, entrant: &str) -> &Loss {
		&self.entrants[entrant]
	}
}

/// One ordering's, of a model that never saw its fold.
struct Out {
	loss: f64,
	top3: Option<f64>,
}

/// `entrant` on every ordering, each scored by a fit on `share` of the other folds'.
fn held_out(entrant: &dyn Strategy, all: &[Ordering], fold: &[usize], share: f64) -> Result<Vec<Out>> {
	let mut out: Vec<Option<Out>> = all.iter().map(|_| None).collect();
	for f in 0..FOLDS {
		let mut train: Vec<&Ordering> = all.iter().zip(fold).filter(|(_, g)| **g != f).map(|(o, _)| o).collect();
		// a fixed shuffle, so a smaller share is a part of a larger one and no share is one corner of a city
		let mut rng = Rng(1);
		for i in (1..train.len()).rev() {
			train.swap(i, rng.below(i + 1));
		}
		train.truncate((train.len() as f64 * share).ceil() as usize);
		let s = entrant.fit(&train)?;
		for (i, o) in all.iter().enumerate().filter(|(i, _)| fold[*i] == f) {
			let score = s.score(o);
			out[i] = Some(Out {
				loss: o.loss(&score).0,
				top3: o.top3(&score),
			});
		}
	}
	Ok(out.into_iter().map(|o| o.expect("every ordering is in a fold")).collect())
}

/// Each ordering's fold: the blocks, largest first, each into the fold that holds least, so two runs of the
/// table are comparable.
fn folds(block: &[[i64; 2]]) -> Result<Vec<usize>> {
	let mut sizes: IndexMap<[i64; 2], usize> = IndexMap::new();
	for b in block {
		*sizes.entry(*b).or_default() += 1;
	}
	ensure!(
		sizes.len() >= FOLDS,
		"the orderings held were asked from {} blocks of {BLOCK_KM} km, and holding out needs {FOLDS}",
		sizes.len()
	);
	sizes.sort_by(|a, n, b, m| m.cmp(n).then(a.cmp(b)));
	let mut held = [0; FOLDS];
	for n in sizes.values_mut() {
		let f = (0..FOLDS).min_by_key(|&f| held[f]).expect("there are folds");
		held[f] += *n;
		*n = f;
	}
	Ok(block.iter().map(|b| sizes[b]).collect())
}

/// Where 90 % of resamples of the blocks put the mean of `d`.
fn interval(all: &[Ordering], d: &[f64], block: &[[i64; 2]]) -> [f64; 2] {
	let mut by: IndexMap<[i64; 2], (f64, f64)> = IndexMap::new();
	for ((o, d), b) in all.iter().zip(d).zip(block) {
		let e = by.entry(*b).or_default();
		e.0 += o.weight() * d;
		e.1 += o.weight();
	}
	let mut rng = Rng(1);
	let mut means: Vec<f64> = (0..RESAMPLES)
		.map(|_| {
			let (d, w) = (0..by.len()).map(|_| by[rng.below(by.len())]).fold((0., 0.), |a, b| (a.0 + b.0, a.1 + b.1));
			d / w
		})
		.collect();
	means.sort_by(f64::total_cmp);
	[0.05, 0.95].map(|q| means[(q * (RESAMPLES - 1) as f64) as usize])
}

/// Of `(weight, value)`s; none of none.
fn mean(of: impl Iterator<Item = (f64, f64)>) -> Option<f64> {
	let (w, v) = of.fold((0., 0.), |(w, v), (a, b)| (w + a, v + a * b));
	(w > 0.).then(|| v / w)
}

/// SplitMix64: the table is the same on every run.
struct Rng(u64);
impl Rng {
	fn below(&mut self, n: usize) -> usize {
		self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
		let mut z = self.0;
		z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
		z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
		((z ^ (z >> 31)) % n as u64) as usize
	}
}
