//! A pull under way, as its host tells it: each round of what the study lacks and each listing of it
//! answered, by the tile of the node it is asked from.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Ask, grid::Bbox};

/// How far back is old, as a person picks it for a refresh: as written, and its seconds, each about twice
/// the one before.
pub const OLDER: [(&str, u64); 15] = [
	("1h", HOUR),
	("2h", 2 * HOUR),
	("4h", 4 * HOUR),
	("8h", 8 * HOUR),
	("16h", 16 * HOUR),
	("1d", DAY),
	("2d", 2 * DAY),
	("4d", 4 * DAY),
	("1w", 7 * DAY),
	("2w", 14 * DAY),
	("1M", 30 * DAY),
	("2M", 60 * DAY),
	("4M", 120 * DAY),
	("8M", 240 * DAY),
	("1y", 365 * DAY),
];
const HOUR: u64 = 3_600;
const DAY: u64 = 24 * HOUR;

/// What a host tells of its pull.
#[derive(Debug)]
pub enum Told<'a> {
	/// A round of what the study lacks.
	Round(&'a [Ask]),
	/// One listing of it answered, and the USD it was charged.
	Answered(&'a Ask, f64),
}

/// A pull so far.
#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Progress {
	/// Each tile asked of.
	pub tiles: Vec<Tile>,
	/// USD spent.
	pub usd: f64,
	/// Listings the pull's quote expects in all; none: it knows only its first round.
	pub expected: Option<f64>,
	/// The most a listing comes to in USD: what one is reckoned at until one is answered.
	pub listing_usd: f64,
	/// Seconds it had run when last told.
	pub secs: f64,
}
impl Progress {
	pub fn new(expected: Option<f64>, listing_usd: f64) -> Self {
		Self {
			tiles: Vec::new(),
			usd: 0.,
			expected,
			listing_usd,
			secs: 0.,
		}
	}

	/// `told`, `secs` into the pull.
	pub fn hear(&mut self, told: Told<'_>, secs: f64) {
		let tile = |a: &Ask| a.node().expect("a study's listing is asked from a node").tile;
		self.secs = secs;
		match told {
			Told::Round(asks) =>
				for at in asks.iter().map(tile) {
					match self.tiles.iter_mut().find(|t| t.tile == at) {
						Some(t) => t.asked += 1,
						None => self.tiles.push(Tile { tile: at, asked: 1, answered: 0 }),
					}
				},
			Told::Answered(a, usd) => {
				let at = tile(a);
				let t = self.tiles.iter_mut().find(|t| t.tile == at).expect("a listing answered is of a round told");
				t.answered += 1;
				assert!(t.answered <= t.asked, "{at:?} answered more listings than it was asked");
				self.usd += usd;
			}
		}
	}

	pub fn left(&self) -> Left {
		let (answered, asked) = self.tiles.iter().fold((0, 0), |(d, a), t| (d + t.answered, a + t.asked));
		let left = self.expected.map_or(f64::from(asked), |e| e.max(f64::from(asked))) - f64::from(answered);
		let (to_go_usd, to_go_secs) = match answered {
			0 => (left * self.listing_usd, None),
			d => (left * self.usd / f64::from(d), Some(left * self.secs / f64::from(d))),
		};
		Left {
			answered,
			asked,
			usd: self.usd,
			to_go_usd,
			to_go_secs,
		}
	}
}

/// A tile asked of, and of its listings how many are asked and how many answered.
#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Tile {
	pub tile: Bbox,
	pub asked: u32,
	pub answered: u32,
}

/// Where a pull stands: its listings answered and asked, spent, and what is left of what its quote
/// expects, at the pace so far.
#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Left {
	pub answered: u32,
	pub asked: u32,
	pub usd: f64,
	pub to_go_usd: f64,
	/// None until a listing is answered: no pace yet.
	pub to_go_secs: Option<f64>,
}
