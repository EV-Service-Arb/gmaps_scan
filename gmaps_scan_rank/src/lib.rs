#![doc = include_str!("../README.md")]

mod corpus;
pub mod fit;
mod league;

pub use corpus::{Corpus, K, Ordering};
use eyre::Result;
use gmaps_scan_core::rank::{DIST, N, NAMES, REV};
pub use league::{FOLDS, League, Loss};

/// Google's log-preference for each business of an ordering, asked for its term from its place.
///
/// `exp(score)` is the Plackett–Luce weight, so the loss reads differences and the absolute
/// level is the strategy's own to calibrate. A strategy whose output is ordinal does not belong
/// here — it would win or lose on an arbitrary scale.
pub trait Strength: Send + Sync {
	/// One per business, in [`Ordering::biz`]'s order. All of them at once: a rival is part of what a business
	/// is worth. `biz`'s order is Google's answer, and nothing may be read off it.
	fn score(&self, o: &Ordering) -> Vec<f64>;
}

/// An entrant. Everything it learns, it learns in `fit` from the orderings it is handed.
///
/// `fit` returns a fresh [`Strength`] rather than mutating `self`: the harness fits the same entrant
/// once per fold, and fold independence should be structural rather than remembered.
pub trait Strategy {
	fn name(&self) -> &str;
	fn fit(&self, train: &[&Ordering]) -> Result<Box<dyn Strength>>;
}

/// A coefficient set over `core::rank`'s five features, with a mask saying which are estimated.
/// Masked-off coefficients stay at Adam's zero init, so the all-off entrant scores every competitor
/// the same — the premise this whole model replaces, made runnable so it can be beaten on the record.
pub struct Linear {
	name: String,
	on: [bool; N],
}

impl Linear {
	/// Every competitor counts the same. The null every other entrant is read against.
	pub fn flat() -> Self {
		Self {
			name: "FLAT".to_owned(),
			on: [false; N],
		}
	}

	/// Reviews and geometry only — prominence without relevance.
	pub fn reviews() -> Self {
		let mut on = [false; N];
		(on[REV], on[DIST]) = (true, true);
		Self { name: "REVIEWS".to_owned(), on }
	}

	/// What ships today.
	pub fn fitted() -> Self {
		Self {
			name: "FITTED".to_owned(),
			on: [true; N],
		}
	}

	/// `FITTED` with one feature refitted out — the held-out counterpart of `fit`'s in-sample
	/// "loss if dropped" column.
	pub fn without(i: usize) -> Self {
		let mut on = [true; N];
		on[i] = false;
		Self {
			name: format!("FITTED −{}", NAMES[i]),
			on,
		}
	}

	pub fn ladder() -> Vec<Self> {
		let mut out = vec![Self::flat(), Self::reviews(), Self::fitted()];
		out.extend((0..N).map(Self::without));
		out
	}
}

impl Strategy for Linear {
	fn name(&self) -> &str {
		&self.name
	}

	fn fit(&self, train: &[&Ordering]) -> Result<Box<dyn Strength>> {
		Ok(Box::new(Coefficients(fit::Read::of(train).adam(self.on).0)))
	}
}

struct Coefficients([f64; N]);
impl Strength for Coefficients {
	fn score(&self, o: &Ordering) -> Vec<f64> {
		fit::features(o).iter().map(|x| fit::score(&self.0, x)).collect()
	}
}
