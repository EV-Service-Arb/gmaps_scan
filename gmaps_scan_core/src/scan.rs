//! A rank scan: where one business sits in Google's ordering for a few terms, asked again from every
//! point of a grid around it, and what that says. Every point hands back the whole ordering, so a scan
//! of our place also ranks every rival on it. A scan of "this area" follows no one and ranks rivals alone.
//!
//! The figures of one business over the cells answered (deselected and failed points are in no
//! denominator), its rank r in each a place 1 to D = [`Setup::depth`], or not found:
//!
//! ```text
//! found in   |{r found}| of |P|
//! ARP        mean r over the cells it is found in; none when found in none
//! ATRP       mean over P, not found counted as D + 1
//! SoLV       share of P with r ≤ 3, in %
//! ```
//!
//! Over several terms the (point, term) cells are pooled, each term weighed alike.
use std::collections::{BTreeSet, HashMap};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
	Around, Ask, DEPTH_STEP, Fields, Invalid, LatLng, Listing, MAX_DEPTH, Place, ai,
	definition::{depth, ensure, language, sha256},
	pack::PackAt,
};

/// Of [`Shape::Square`]'s side.
pub const MAX_SIDE: u8 = 15;
/// Of [`Shape::Rings`]: 1 + 3k(k + 1) points, 169 at 7, the centre alone at 0.
pub const MAX_RINGS: u8 = 7;
pub const MIN_SPACING_M: u32 = 100;
pub const MAX_SPACING_M: u32 = 20_000;
/// Of [`Setup::terms`].
pub const MAX_TERMS: usize = 10;
/// Of [`Source::Answers`]' rivals.
pub const MAX_RIVALS: usize = 10;

/// Judgment, not measurement: a quadrant whose ATRP is at most this is held…
pub const HELD_ATRP: f64 = 3.;
/// …and one over this is weak: the bubbles' 1–3 and 4–10 bands.
pub const WEAK_ATRP: f64 = 10.;
/// Judgment: a quadrant's pressure percentile under this is low.
pub const LOW_PRESSURE: f64 = 50.;

const M_PER_DEG: f64 = 111_320.;

/// Per term, per point of [`Setup::points`]: its answer; none where it is off or unanswered.
pub type Cells = Vec<Vec<Option<Answer>>>;

/// What a scan asks. The same setup asked again is the same scan run again, comparable point by point.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Setup {
	/// None: "this area", where only rivals are ranked.
	pub target: Option<Target>,
	/// Each asked as it is.
	pub terms: Vec<String>,
	/// ISO 639-1, as the terms are written.
	pub language: String,
	pub shape: Shape,
	/// Between neighbouring points: along a row, or from one ring to the next; for one point, the area it stands for.
	/// None for an engine asked of a country: it stands for no area.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub spacing_m: Option<u32>,
	/// The grid's middle point.
	pub center: LatLng,
	/// Points deselected (water, a park): neither asked nor billed. By [`Setup::points`]' index, ascending.
	pub off: Vec<u16>,
	/// How far down an ordering is read: a place past it is not found.
	pub depth: u8,
	pub source: Source,
}
impl Setup {
	pub fn check(&self) -> Result<(), Invalid> {
		ensure(
			!self.terms.is_empty() && self.terms.len() <= MAX_TERMS,
			format!("{} terms: a scan asks 1 to {MAX_TERMS}", self.terms.len()),
		)?;
		for (i, t) in self.terms.iter().enumerate() {
			ensure(!t.trim().is_empty() && t.trim() == t, format!("the term {t:?} is not trimmed text"))?;
			ensure(!self.terms[..i].contains(t), format!("the term {t:?} is asked twice"))?;
		}
		match self.shape {
			Shape::Square { side } => ensure(side % 2 == 1 && (3..=MAX_SIDE).contains(&side), format!("a square of side {side} is not odd, 3 to {MAX_SIDE}"))?,
			Shape::Rings { rings } => ensure(rings <= MAX_RINGS, format!("{rings} rings are more than {MAX_RINGS}"))?,
		}
		match &self.source {
			Source::Answers { engine, .. } if !engine.at_point() => ensure(
				self.spacing_m.is_none(),
				format!("{engine:?} is asked of a country: a spacing of {:?} m stands for nothing", self.spacing_m),
			)?,
			_ => ensure(
				self.spacing_m.is_some_and(|s| (MIN_SPACING_M..=MAX_SPACING_M).contains(&s)),
				format!("a spacing of {:?} m is not {MIN_SPACING_M} to {MAX_SPACING_M} m", self.spacing_m),
			)?,
		}
		self.center.check()?;
		if let Some(t) = &self.target {
			ensure(!t.place_id.is_empty() && !t.name.trim().is_empty(), format!("target {t:?} names no place"))?;
			ensure(t.site.as_deref().is_none_or(|s| !s.trim().is_empty()), format!("target {t:?} names an empty site"))?;
			t.at.check()?;
		}
		let n = self.n();
		ensure(self.off.windows(2).all(|w| w[0] < w[1]), "the points off are not ascending, each once".to_owned())?;
		ensure(self.off.last().is_none_or(|&i| usize::from(i) < n), format!("a point off is past the grid's {n}"))?;
		ensure(self.off.len() < n, "every point is off".to_owned())?;
		language(&self.language)?;
		ensure(
			depth(self.depth),
			format!("an ordering is read by {DEPTH_STEP} to {MAX_DEPTH}: a depth of {} is not one", self.depth),
		)?;
		match &self.source {
			Source::Listing => Ok(()),
			Source::MapsPack { zoom, .. } => ensure((3..=21).contains(zoom), format!("a zoom of {zoom} is not 3 to 21")),
			Source::Answers { engine, rivals } => {
				if let ai::Engine::ChatGpt { country } | ai::Engine::Perplexity { country } = engine {
					ensure(
						country.len() == 2 && country.bytes().all(|b| b.is_ascii_uppercase()),
						format!("{country:?} is not a country's two-letter code"),
					)?;
					ensure(n == 1, format!("{engine:?} is asked of a country, not a point: a grid of {n} would ask it {n} times alike"))?;
				}
				ensure(rivals.len() <= MAX_RIVALS, format!("{} rivals: an answer is read for at most {MAX_RIVALS}", rivals.len()))?;
				for (i, r) in rivals.iter().enumerate() {
					ensure(!r.id.is_empty() && !r.name.trim().is_empty(), format!("rival {r:?} names no place"))?;
					ensure(r.site.as_deref().is_none_or(|s| !s.trim().is_empty()), format!("rival {r:?} names an empty site"))?;
					ensure(
						!rivals[..i].iter().any(|o| o.id == r.id) && self.target.as_ref().is_none_or(|t| t.place_id != r.id),
						format!("rival {r:?} is read for twice"),
					)?;
				}
				Ok(())
			}
		}
	}

	/// SHA-256 of the setup, hex.
	pub fn id(&self) -> String {
		sha256(self)
	}

	/// Every point, those off included, so an index is the same whatever is deselected.
	pub fn points(&self) -> Vec<Point> {
		let s = self.spacing_m.map(f64::from);
		let spaced = "a setup of more than its centre is spaced, checked";
		let offsets: Vec<(f64, f64)> = match self.shape {
			Shape::Square { side } => {
				let s = s.expect(spaced);
				let half = f64::from(side.div_euclid(2));
				(0..side)
					.flat_map(|row| (0..side).map(move |col| ((f64::from(col) - half) * s, (half - f64::from(row)) * s)))
					.collect()
			}
			Shape::Rings { rings } => std::iter::once((0., 0.))
				.chain((1..=u32::from(rings)).flat_map(|k| {
					(0..6 * k).map(move |j| {
						let turn = std::f64::consts::TAU * f64::from(j) / f64::from(6 * k);
						let s = s.expect(spaced);
						(f64::from(k) * s * turn.cos(), f64::from(k) * s * turn.sin())
					})
				}))
				.collect(),
		};
		let (lat0, lng0) = (self.center.lat, self.center.lng);
		let r = |v: f64| (v * 1e7).round() / 1e7;
		offsets
			.into_iter()
			.map(|(east_m, north_m)| Point {
				at: [r(lat0 + north_m / M_PER_DEG), r(lng0 + east_m / (M_PER_DEG * lat0.to_radians().cos()))],
				east_m,
				north_m,
			})
			.collect()
	}

	pub fn n(&self) -> usize {
		match self.shape {
			Shape::Square { side } => usize::from(side) * usize::from(side),
			Shape::Rings { rings } => 1 + 3 * usize::from(rings) * (usize::from(rings) + 1),
		}
	}

	/// The points asked, by index.
	pub fn on(&self) -> impl Iterator<Item = usize> + '_ {
		(0..self.n()).filter(|i| self.off.binary_search(&u16::try_from(*i).expect("a grid is under 65 536 points")).is_err())
	}

	/// The orderings a run asks, one ask each to its depth; the places they name are asked after.
	pub fn searches(&self) -> crate::Searches {
		let first = self.on().count() * self.terms.len();
		crate::Searches {
			first,
			expected: None,
			at_most: first,
		}
	}

	/// What `term` (by [`Setup::terms`]' index) from `at` asks: a cell's ask, whose key is what it is held under.
	pub fn ask(&self, term: usize, at: [f64; 2]) -> Ask {
		let term = self.terms[term].clone();
		match &self.source {
			Source::Listing => Ask::Listing {
				listing: Listing {
					term,
					around: Around::Near { at, radius_m: self.reach_m() },
					language: self.language.clone(),
				},
				depth: self.depth,
				fields: Fields::Ids,
				node: None,
			},
			Source::MapsPack { zoom, device } => Ask::Pack(PackAt {
				term,
				at,
				zoom: *zoom,
				device: *device,
				language: self.language.clone(),
				depth: self.depth,
			}),
			Source::Answers { engine, .. } => Ask::Answer(ai::Ask {
				engine: engine.clone(),
				prompt: term,
				language: self.language.clone(),
				at: engine.at_point().then_some(at),
			}),
		}
	}

	/// Who an answer is read for: the target, then [`Source::Answers`]' rivals.
	pub fn tracked(&self) -> Vec<ai::Tracked> {
		let rivals = match &self.source {
			Source::Answers { rivals, .. } => rivals.as_slice(),
			Source::Listing | Source::MapsPack { .. } => &[],
		};
		self.target
			.iter()
			.map(|t| ai::Tracked {
				id: t.place_id.clone(),
				name: t.name.clone(),
				site: t.site.clone(),
			})
			.chain(rivals.iter().cloned())
			.collect()
	}

	/// The area a point stands for, as a circle's radius: what a listing from it reaches about.
	pub fn reach_m(&self) -> f64 {
		let radius = f64::from(self.spacing_m.expect("a listing's setup is spaced, checked")) / std::f64::consts::PI.sqrt();
		(radius * 10.).round() / 10.
	}

	/// Why two setups' points are not one another's, if they are not.
	pub fn comparable(&self, then: &Self) -> Result<(), Incomparable> {
		if (&self.source, &self.language) != (&then.source, &then.language) {
			Err(Incomparable::Source)
		} else {
			self.same_points(then)
		}
	}

	/// Why two setups' points, read to one depth, are not one another's whatever their sources.
	fn same_points(&self, then: &Self) -> Result<(), Incomparable> {
		if (self.shape, self.spacing_m, self.center) != (then.shape, then.spacing_m, then.center) {
			Err(Incomparable::Grid)
		} else if self.depth != then.depth {
			Err(Incomparable::Depth)
		} else {
			Ok(())
		}
	}
}

/// The business a scan follows.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[schemars(rename = "ScanTarget")]
#[serde(deny_unknown_fields)]
pub struct Target {
	/// Places' id.
	pub place_id: String,
	pub name: String,
	pub at: LatLng,
	/// Its website, where an AI answer is read for it.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub site: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Shape {
	/// `side` × `side` points, `side` odd, north-west first, row by row.
	Square { side: u8 },
	/// A point on the centre and 6k on ring k, ring by ring, each from east counter-clockwise (docs/rings.typ).
	Rings { rings: u8 },
}

/// Where the orderings come from. Every scan names its own, and no two of different sources are read
/// as one: [`Read::agreement`] measures how far they agree.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[schemars(rename = "ScanSource")]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Source {
	/// A listing near the point ([`crate::Around::Near`]), of whichever [`crate::Via`] a run names: an
	/// ordering that correlates with the local pack a customer sees in Maps and is not it.
	Listing,
	/// Maps' own listing centred on the point at `zoom` on `device`, ads left out
	/// ([`crate::pack::PackAt`]), of whoever the host attached.
	MapsPack { zoom: u8, device: Device },
	/// An AI engine's answer to each term as a searcher's prompt ([`crate::ai`]): who it names, in order, of
	/// the target and `rivals` and those the engine itself names. Asked at the point where the engine takes
	/// one, else of its country, the setup then one point.
	Answers { engine: ai::Engine, rivals: Vec<ai::Tracked> },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[schemars(rename = "ScanDevice")]
#[serde(rename_all = "lowercase")]
pub enum Device {
	Desktop,
	Mobile,
}

/// A point of the grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
	/// [lat, lon], rounded to 1e-7°: what is asked from it is the cache's key.
	pub at: [f64; 2],
	/// From the centre, flat about it.
	pub east_m: f64,
	pub north_m: f64,
}

/// What keeps two scans' points apart.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, strum::Display)]
pub enum Incomparable {
	#[strum(serialize = "their orderings come from different sources")]
	Source,
	#[strum(serialize = "their grids differ in shape, spacing or centre")]
	Grid,
	/// ATRP counts a miss as depth + 1, so it moves with the depth alone.
	#[strum(serialize = "their depths differ, so a miss counts differently")]
	Depth,
}

/// Where a business is in one ordering.
#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum Rank {
	At(u8),
	/// Not within the depth read.
	Past,
}

/// One ordering, as answered at a point for a term.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Answer {
	/// In its order, to the depth.
	pub ids: Vec<String>,
	/// Unix seconds it was fetched.
	pub fetched_s: u64,
	/// The sources it gives, in its order: an AI answer's; an ordering of Maps cites none.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub cited: Vec<String>,
}

/// A scan as held: what each point answered for each term, and the places it names.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Read {
	pub setup: Setup,
	pub cells: Cells,
	/// Of the places the cells name, those whose details are held.
	pub places: Vec<Place>,
}
impl Read {
	/// Where `id` is at `point` for term `term`; none where the point is off or unanswered.
	pub fn rank(&self, id: &str, term: usize, point: usize) -> Option<Rank> {
		let a = self.cells[term][point].as_ref()?;
		Some(match a.ids.iter().take(usize::from(self.setup.depth)).position(|x| x == id) {
			Some(i) => Rank::At(u8::try_from(i + 1).expect("a depth is a u8")),
			None => Rank::Past,
		})
	}

	/// `id`'s figures over `terms` at `points`.
	pub fn figures(&self, id: &str, terms: &[usize], points: &[usize]) -> Figures {
		let past = f64::from(self.setup.depth) + 1.;
		let all: Vec<f64> = terms
			.iter()
			.flat_map(|&t| points.iter().filter_map(move |&p| self.rank(id, t, p)))
			.map(|r| match r {
				Rank::At(r) => f64::from(r),
				Rank::Past => past,
			})
			.collect();
		let found: Vec<f64> = all.iter().copied().filter(|r| *r < past).collect();
		let mean = |v: &[f64]| (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
		Figures {
			found: found.len(),
			answered: all.len(),
			arp: mean(&found),
			atrp: mean(&all),
			solv: mean(&all.iter().map(|r| if *r <= 3. { 100. } else { 0. }).collect::<Vec<_>>()),
		}
	}

	/// Every point asked.
	pub fn asked(&self) -> Vec<usize> {
		self.setup.on().collect()
	}

	/// Every business but the target named at any point for `terms`, with its figures over every point
	/// asked: most SoLV first, then least ATRP.
	pub fn rivals(&self, terms: &[usize]) -> Vec<(String, Figures)> {
		let target = self.setup.target.as_ref().map(|t| t.place_id.as_str());
		let seen: BTreeSet<&str> = terms
			.iter()
			.flat_map(|&t| self.cells[t].iter().flatten())
			.flat_map(|a| a.ids.iter().take(usize::from(self.setup.depth)).map(String::as_str))
			.filter(|id| Some(*id) != target)
			.collect();
		let points = self.asked();
		let mut out: Vec<(String, Figures)> = seen.into_iter().map(|id| (id.to_owned(), self.figures(id, terms, &points))).collect();
		// every rival named is found somewhere, so both are some
		let key = |f: &Figures| (f.solv.expect("answered"), -f.atrp.expect("answered"));
		out.sort_by(|a, b| key(&b.1).partial_cmp(&key(&a.1)).expect("figures are finite").then_with(|| a.0.cmp(&b.0)));
		out
	}

	/// Every business ranked above `id` at a cell of `terms`, most cells first: where `id` loses, and to whom.
	pub fn above(&self, id: &str, terms: &[usize]) -> Vec<Above> {
		let depth = usize::from(self.setup.depth);
		let points = self.setup.points();
		let places = self.by_id();
		let at = |x: &str| {
			places
				.get(x)
				.map(|p| p.at)
				.or_else(|| self.setup.target.as_ref().filter(|t| t.place_id == x).map(|t| [t.at.lat, t.at.lng]))
		};
		let mut out: Vec<(Above, Vec<f64>)> = Vec::new();
		let mut index: HashMap<&str, usize> = HashMap::new();
		for &t in terms {
			for (p, a) in self.cells[t].iter().enumerate() {
				let Some(a) = a else { continue };
				let ids = &a.ids[..a.ids.len().min(depth)];
				let mine = ids.iter().position(|x| x == id);
				for (r, x) in ids[..mine.unwrap_or(ids.len())].iter().enumerate() {
					let i = *index.entry(x.as_str()).or_insert_with(|| {
						out.push((
							Above {
								id: x.clone(),
								cells: 0,
								takes: 0,
								nearer_m: None,
							},
							Vec::new(),
						));
						out.len() - 1
					});
					let (above, edges) = &mut out[i];
					above.cells += 1;
					above.takes += usize::from(r < 3 && mine.is_none_or(|m| m >= 3));
					if let (Some(theirs), Some(ours)) = (at(x), at(id)) {
						edges.push(metres(points[p].at, ours) - metres(points[p].at, theirs));
					}
				}
			}
		}
		let mut out: Vec<Above> = out
			.into_iter()
			.map(|(mut a, edges)| {
				a.nearer_m = (!edges.is_empty()).then(|| edges.iter().sum::<f64>() / edges.len() as f64);
				a
			})
			.collect();
		out.sort_by(|a, b| b.cells.cmp(&a.cells).then(b.takes.cmp(&a.takes)).then_with(|| a.id.cmp(&b.id)));
		out
	}

	/// `id`'s figures in each quadrant about the centre, a point on an axis in every quadrant it borders;
	/// `pressure` is a study's percentile per point of [`Setup::points`], when one covers them.
	pub fn quadrants(&self, id: &str, terms: &[usize], pressure: Option<&[f64]>) -> [Quadrant; 4] {
		let points = self.setup.points();
		if let Some(p) = pressure {
			assert_eq!(p.len(), points.len(), "one pressure per point");
		}
		[Corner::NorthWest, Corner::NorthEast, Corner::SouthWest, Corner::SouthEast].map(|corner| {
			let (east, north) = match corner {
				Corner::NorthWest => (false, true),
				Corner::NorthEast => (true, true),
				Corner::SouthWest => (false, false),
				Corner::SouthEast => (true, false),
			};
			// a point is on an axis within a millimetre of it
			let side = |v: f64, plus: bool| if plus { v > -1e-3 } else { v < 1e-3 };
			let mine: Vec<usize> = self.setup.on().filter(|&i| side(points[i].east_m, east) && side(points[i].north_m, north)).collect();
			let figures = self.figures(id, terms, &mine);
			let pressure = pressure.filter(|_| !mine.is_empty()).map(|p| mine.iter().map(|&i| p[i]).sum::<f64>() / mine.len() as f64);
			let verdict = figures.atrp.map(|atrp| match (atrp > WEAK_ATRP, pressure) {
				_ if atrp <= HELD_ATRP => Verdict::Held,
				(true, Some(p)) if p < LOW_PRESSURE => Verdict::CheapestGain,
				(true, Some(_)) => Verdict::Contested,
				(true, None) => Verdict::Weak,
				(false, _) => Verdict::WithinReach,
			});
			Quadrant { corner, figures, pressure, verdict }
		})
	}

	/// Per point, how many places `id` rose for `term` since `then`, a miss counted as depth + 1; none
	/// where either is unanswered or did not ask the term.
	pub fn moved(&self, then: &Self, id: &str, term: &str) -> Result<Vec<Option<i16>>, Incomparable> {
		self.setup.comparable(&then.setup)?;
		let place = |read: &Self, p: usize| -> Option<i16> {
			Some(match read.rank(id, read.term(term)?, p)? {
				Rank::At(r) => i16::from(r),
				Rank::Past => i16::from(read.setup.depth) + 1,
			})
		};
		Ok((0..self.setup.n()).map(|p| Some(place(then, p)? - place(self, p)?)).collect())
	}

	/// How far `other`'s orderings agree with these for `id`, per term both ask: Spearman's ρ over the
	/// points both answered, a miss counted as depth + 1; none under 3 points or where either never
	/// varies. Meant for two sources' scans of one grid.
	pub fn agreement(&self, other: &Self, id: &str) -> Result<Vec<Agreement>, Incomparable> {
		self.setup.same_points(&other.setup)?;
		let past = |r: Rank| match r {
			Rank::At(r) => f64::from(r),
			Rank::Past => f64::from(self.setup.depth) + 1.,
		};
		Ok(self
			.setup
			.terms
			.iter()
			.enumerate()
			.filter_map(|(t, term)| {
				let o = other.term(term)?;
				let (a, b): (Vec<f64>, Vec<f64>) = (0..self.setup.n()).filter_map(|p| Some((past(self.rank(id, t, p)?), past(other.rank(id, o, p)?)))).unzip();
				Some(Agreement {
					term: term.clone(),
					points: a.len(),
					rho: (a.len() >= 3).then(|| pearson(&ranked(&a), &ranked(&b))).flatten(),
				})
			})
			.collect())
	}

	/// A term's index, by its text.
	pub fn term(&self, text: &str) -> Option<usize> {
		self.setup.terms.iter().position(|t| t == text)
	}

	/// The places named, by id.
	pub fn by_id(&self) -> HashMap<&str, &Place> {
		self.places.iter().map(|p| (p.id.as_str(), p)).collect()
	}

	/// What `id` is called: a tracked business's name, one an engine named, or a described place's.
	pub fn label(&self, id: &str) -> Option<String> {
		if let Some(name) = id.strip_prefix("named:") {
			return Some(name.to_owned());
		}
		self.setup
			.tracked()
			.into_iter()
			.find(|t| t.id == id)
			.map(|t| t.name)
			.or_else(|| self.by_id().get(id).map(|p| p.name.clone()))
	}

	/// The cells of `terms` that cite a page of `id`'s site or carry its place id; none where it is not tracked.
	pub fn cited_in(&self, id: &str, terms: &[usize]) -> Option<usize> {
		let tracked = self.setup.tracked().into_iter().find(|t| t.id == id)?;
		Some(
			terms
				.iter()
				.flat_map(|&t| self.cells[t].iter().flatten())
				.filter(|a| a.cited.iter().any(|u| tracked.mine(u)))
				.count(),
		)
	}

	/// Every host the answers of `terms` cite, with the cells citing it: most first.
	pub fn sources(&self, terms: &[usize]) -> Vec<Cited> {
		let mut cells: HashMap<String, usize> = HashMap::new();
		for a in terms.iter().flat_map(|&t| self.cells[t].iter().flatten()) {
			let hosts: BTreeSet<String> = a.cited.iter().map(|u| ai::host(u)).collect();
			for h in hosts {
				*cells.entry(h).or_default() += 1;
			}
		}
		let mut out: Vec<Cited> = cells.into_iter().map(|(host, cells)| Cited { host, cells }).collect();
		out.sort_by(|a, b| b.cells.cmp(&a.cells).then_with(|| a.host.cmp(&b.host)));
		out
	}
}

/// A host the answers cite ([`Read::sources`]).
#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Cited {
	pub host: String,
	pub cells: usize,
}

/// A business ranked above another at some cells ([`Read::above`]).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Above {
	pub id: String,
	/// The cells it is ranked above the other at.
	pub cells: usize,
	/// Of those, where it is in the top 3 and the other is not.
	pub takes: usize,
	/// Over those cells, how much nearer the searcher it stood than the other, mean metres; none where either's
	/// point is not held.
	pub nearer_m: Option<f64>,
}

/// Two scans' agreement on one term.
#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Agreement {
	pub term: String,
	pub rho: Option<f64>,
	/// Answered in both.
	pub points: usize,
}

/// One business's figures over some cells (the module's doc).
#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Copy, Debug, JsonSchema, PartialEq, Serialize)]
pub struct Figures {
	pub found: usize,
	/// |P|: the cells answered.
	pub answered: usize,
	pub arp: Option<f64>,
	pub atrp: Option<f64>,
	/// In %.
	pub solv: Option<f64>,
}

#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum Corner {
	NorthWest,
	NorthEast,
	SouthWest,
	SouthEast,
}

/// What a quadrant's ATRP says against its pressure, by the judgment constants above.
#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, strum::Display)]
pub enum Verdict {
	#[strum(serialize = "held")]
	Held,
	/// Weak where rivals press little.
	#[strum(serialize = "cheapest gain")]
	CheapestGain,
	/// Weak where rivals press hard.
	#[strum(serialize = "contested")]
	Contested,
	/// Weak, and no study says what presses there.
	#[strum(serialize = "weak")]
	Weak,
	#[strum(serialize = "within reach")]
	WithinReach,
}

#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Quadrant {
	pub corner: Corner,
	pub figures: Figures,
	/// Mean percentile of a study's pressure under its points; none without one.
	pub pressure: Option<f64>,
	/// None where nothing is answered.
	pub verdict: Option<Verdict>,
}

/// Flat about their middle: a grid's few kilometres.
fn metres(a: [f64; 2], b: [f64; 2]) -> f64 {
	let lat = (a[0] + b[0]) / 2.;
	((a[0] - b[0]) * M_PER_DEG).hypot((a[1] - b[1]) * M_PER_DEG * lat.to_radians().cos())
}

/// Each value's rank among `v`, 1 the least, a tie the mean of the ranks it spans.
fn ranked(v: &[f64]) -> Vec<f64> {
	let mut order: Vec<usize> = (0..v.len()).collect();
	order.sort_by(|&a, &b| v[a].total_cmp(&v[b]));
	let mut out = vec![0.; v.len()];
	let mut i = 0;
	while i < order.len() {
		let j = (i..order.len()).take_while(|&j| v[order[j]] == v[order[i]]).last().expect("i itself");
		for &k in &order[i..=j] {
			out[k] = (i + j) as f64 / 2. + 1.;
		}
		i = j + 1;
	}
	out
}

/// None where either never varies.
fn pearson(a: &[f64], b: &[f64]) -> Option<f64> {
	let n = a.len() as f64;
	let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
	let cov: f64 = a.iter().zip(b).map(|(x, y)| (x - ma) * (y - mb)).sum();
	let (va, vb): (f64, f64) = (a.iter().map(|x| (x - ma).powi(2)).sum(), b.iter().map(|y| (y - mb).powi(2)).sum());
	(va > 0. && vb > 0.).then(|| cov / (va * vb).sqrt())
}
