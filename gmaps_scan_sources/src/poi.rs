//! Competitor inventory: whoever is already selling the service in the area.
//!
//! ```text
//! a listing over a tile, as held:
//!   ended (nothing more behind it)  → answers the tile and every tile under it
//!   cut short (more behind it)      → a finer pull asks its quadrants
//!   none, or shallower than a pull  → it is asked, to the pull's depth
//! a pull at precision p starts from the tiles of level min(p, 0), unless an ended one over them answers
//! them, or below 0 every tile under one is held: then from those
//! ```
use std::time::{SystemTime, UNIX_EPOCH};

use eyre::{Result, WrapErr, ensure};
use gmaps_scan_core::{
	Around, Ask, Category, Country, Fields, HeldOut, Key, Kind as Described, Listed, Listee, Listing, Node, Place, Reach, Searches, Status, grid::Bbox, payload::Poi, trade_keyword,
};
use indexmap::IndexMap;

use crate::{
	lattice::{Tile, Tiles, quadrants},
	work::{Kind, Work, covers},
};

/// What the sweep asks, each with the index into [`tiers`] of the tier what it returns is filed under:
/// the trade's name and every keyword but the one that is that name, then each additional's name.
pub fn queries(c: &Category) -> Result<Vec<(String, usize)>> {
	let own = trade_keyword(&c.trade)?;
	let trade = std::iter::once(c.trade.name.clone())
		.chain(c.keywords.iter().map(|k| k.text.clone()).filter(|k| *k != own))
		.map(|q| (q, 0));
	let mut out: Vec<(String, usize)> = Vec::new();
	for (q, tier) in trade.chain(c.additional.iter().enumerate().map(|(i, a)| (a.google.name.clone(), i + 1))) {
		match out.iter().find(|(o, _)| *o == q) {
			None => out.push((q, tier)),
			Some((_, t)) => ensure!(*t == tier, "{q:?} is searched for tier {t} and again for tier {tier}, so what it finds cannot be told apart"),
		}
	}
	Ok(out)
}

/// Each tier's name and weight: the trade's at 1, then each additional's.
pub fn tiers(c: &Category) -> Result<Vec<(String, f64)>> {
	let out: Vec<(String, f64)> = std::iter::once((c.trade.name.clone(), 1.))
		.chain(c.additional.iter().map(|a| (a.google.name.clone(), a.weight)))
		.collect();
	for (i, (n, _)) in out.iter().enumerate() {
		ensure!(!out[..i].iter().any(|(o, _)| o == n), "two Google categories are named {n:?}, and a tier is known by its name");
	}
	Ok(out)
}

/// What one listing named, in the order it ranked them. Both the tiled inventory sweep and the probe
/// produce these; the fit reads nothing else.
#[derive(Clone, Debug)]
pub struct Ranking {
	pub from: Region,
	pub term: String,
	pub ids: Vec<String>,
}

/// Where an ordering was asked from, which is what says who could have been in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Region {
	/// A hard filter with nobody standing in it: distance is not defined, and a coefficient fitted on it
	/// would be measuring the tiling.
	Tile(Bbox),
	/// A searcher at it, [lat, lon], whom the list may reach past.
	Point([f64; 2]),
}
impl Region {
	pub fn centre(self) -> [f64; 2] {
		match self {
			Self::Tile(b) => [(b.lat[0] + b.lat[1]) / 2., (b.lon[0] + b.lon[1]) / 2.],
			Self::Point(at) => at,
		}
	}
}
impl From<Around> for Region {
	fn from(a: Around) -> Self {
		match a {
			Around::Tile(b) => Self::Tile(b),
			Around::Near { at, .. } => Self::Point(at),
		}
	}
}

/// The competitors, every ordering the listings that found them handed back, and what each listing
/// holds over every tile.
pub struct Inventory {
	pub pois: Vec<Poi>,
	/// What Excluded dropped in the study's tiles, each filed under the tier its listing would have given it.
	pub excluded: Vec<Poi>,
	pub obs: Vec<Ranking>,
	/// Listings this was answered with: what a pull asks again, if every tile fills as it did.
	pub calls: usize,
	/// Of each tile's listings, by its index in the [`Tiles`] this was read over, those answering it.
	pub held: Vec<HeldOut>,
	tiles: Tiles,
	/// Per query, per tile.
	swept: Vec<Vec<Branch>>,
}
impl Inventory {
	/// What a pull at `reach` buys next of the tiles covering one of `kept`, the tiles at its precision
	/// it asks: whether a quadrant is behind a listing is known only once it is answered, so a pull asks
	/// again until none is lacking.
	pub fn asks(&self, reach: Reach, kept: &[Bbox]) -> Result<Vec<Ask>> {
		let mut out = Vec::new();
		for (q, i) in self.roots(reach, kept)? {
			q.walk(i, &mut |b, level| b.asks(level, reach, kept, &mut out));
		}
		Ok(out)
	}

	/// What a pull at `reach` costs, as [`Self::asks`] it: what this round asks, what is expected, and
	/// the most it can.
	pub fn quote(&self, reach: Reach, kept: &[Bbox]) -> Result<Searches> {
		let roots = self.roots(reach, kept)?;
		let mut at_most = 0;
		for &(q, i) in &roots {
			q.walk(i, &mut |b, level| at_most += b.most(level, reach, kept));
		}
		// each root's: what this pull pays, and what asking it whole does; none when nothing of it was ever answered
		let costs: Vec<Option<(f64, f64)>> = roots
			.iter()
			.map(|&(q, i)| {
				let mut cost = Some((0., 0.));
				q.walk(i, &mut |b, level| {
					cost = match (cost, b.cost(level, reach, kept, true), b.cost(level, reach, kept, false)) {
						(Some((n, f)), Some(dn), Some(df)) => Some((n + dn, f + df)),
						_ => None,
					};
				});
				cost
			})
			.collect();
		let full: Vec<f64> = costs.iter().flatten().map(|c| c.1).collect();
		let unheld = costs.iter().filter(|c| c.is_none()).count();
		let paid: f64 = costs.iter().flatten().map(|c| c.0).sum();
		let expected = match (unheld, full.is_empty()) {
			(0, _) => Some(paid),
			(_, true) => None,
			(n, false) => Some(paid + n as f64 * full.iter().sum::<f64>() / full.len() as f64),
		};
		Ok(Searches {
			first: self.asks(reach, kept)?.len(),
			expected,
			at_most,
		})
	}

	/// Each query's tiles a pull at `reach` starts from: those at its level covering one of `kept` that
	/// no ended listing over them answers.
	fn roots(&self, reach: Reach, kept: &[Bbox]) -> Result<Vec<(Swept<'_>, usize)>> {
		reach.check()?;
		let level = reach.precision.min(0);
		ensure!(
			level == 0 || self.tiles.nests,
			"a ring's tiles overlap, and no coarser tile is made of them: precision {} is under 0",
			reach.precision
		);
		Ok(self
			.swept
			.iter()
			.map(|branches| Swept { tiles: &self.tiles.tiles, branches })
			.flat_map(|q| {
				(0..q.tiles.len())
					.filter(move |&i| q.tiles[i].level == level && wanted(&q.tiles[i].node, kept) && !q.over(i))
					.map(move |i| (q, i))
			})
			.collect())
	}
}

/// The sweep, out of what the work dir and the queries cache hold. A pairing nobody ever harvested
/// yields nothing, which is how a refit reads evidence without turning into a purchase.
///
/// A place is a competitor of the first tier whose listing found it ([`queries`]), unless its name
/// holds an excluded word or it is described as an excluded type or category: then it is
/// [`Inventory::excluded`]. Which listing found a place is what it is filed under. Every tile's answer is
/// read, whatever its level; an ordering is only ever one as Google handed it back.
pub fn cached(category: &Category, tiles: Tiles, work: &Work) -> Result<Inventory> {
	let country: Country = category.country.parse().expect("a studied category is of its area's country (Definition::check)");
	let tiers = tiers(category)?;
	let queries = queries(category)?;
	let start = work.calls(Kind::Inventory);
	// each place, when it was last seen, and the tier of the first listing that found it
	let mut raw: IndexMap<String, (Place, SystemTime, usize)> = IndexMap::new();
	let (mut obs, mut swept) = (Vec::new(), Vec::new());
	for (q, tier) in &queries {
		let (before, spent) = (raw.len(), work.calls(Kind::Inventory));
		let branches: Vec<Branch> = tiles
			.tiles
			.iter()
			.map(|t| Branch::read(work, q, country, t.node, t.level))
			.collect::<Result<_>>()
			.wrap_err_with(|| format!("sweeping {q:?}"))?;
		for b in &branches {
			b.each(&mut |b| {
				let Some(h) = b.held.as_ref().filter(|h| h.fresh) else { return };
				// an ordering of nothing identifies nothing, and it is also what a tile that was never harvested looks like
				if h.listed.places.is_empty() {
					return;
				}
				obs.push(Ranking {
					from: Region::Tile(b.node.tile),
					term: q.clone(),
					ids: h.listed.places.iter().map(|p| p.id().to_owned()).collect(),
				});
				// the freshest answer describing a place is what it is known as of
				for p in &h.listed.places {
					if let Listee::Place(p) = p {
						raw.entry(p.id.clone())
							.and_modify(|e| {
								if e.1 < h.at {
									(e.0, e.1) = (p.clone(), h.at);
								}
							})
							.or_insert((p.clone(), h.at, *tier));
					}
				}
			});
		}
		swept.push(branches);
		// new, not returned: the queries overlap by design, and what the eighth one adds over the seven
		// before it is what says whether it earns its calls
		eprintln!("  {q:?}: {} new of {} listings, {} orderings", raw.len() - before, work.calls(Kind::Inventory) - spent, obs.len(),);
	}
	let calls = work.calls(Kind::Inventory) - start;
	if let Some(a) = work.age(Kind::Inventory) {
		eprintln!("listings: served from cache, {a}");
		if a.stale {
			eprintln!("  past `age.inventory` — shops have opened and closed since. A pull re-asks, and costs what it costs again");
		}
	}
	let (mut out, mut excluded) = (Vec::new(), Vec::new());
	for (p, at, tier) in raw.into_values() {
		if matches!(p.status, Some(Status::ClosedTemporarily | Status::ClosedPermanently)) {
			continue;
		}
		let folded = p.name.to_lowercase();
		let x = &category.excluded;
		let dropped = x.words.iter().any(|w| folded.contains(w.as_str()))
			|| match &p.kind {
				Some(Described::Type { id, .. }) => x.types.contains(id),
				Some(Described::Category { id: Some(id), .. }) => x.categories.contains(id),
				Some(Described::Category { id: None, .. }) | None => false,
			};
		// a coarser tile reaches past the study's own, and what it found there is someone else's map
		if !tiles.tiles.iter().take_while(|t| t.level == 0).any(|t| t.node.tile.contains(p.at)) {
			continue;
		}
		let poi = Poi {
			id: p.id,
			name: p.name,
			addr: p.address.unwrap_or_default(), // a map shows nothing where nothing is said
			lat: p.at[0],
			lng: p.at[1],
			rating: p.rating,
			n_rev: f64::from(p.reviews),
			kind: p.kind,
			web: p.website.unwrap_or_default(),
			tel: p.phone.unwrap_or_default(),
			tier: tiers[tier].0.clone(),
			fetched_s: at.duration_since(UNIX_EPOCH).wrap_err("a cached answer is dated before 1970")?.as_secs(),
		};
		match dropped {
			true => excluded.push(poi),
			false => out.push(poi),
		}
	}
	out.sort_by(|a, b| b.n_rev.total_cmp(&a.n_rev));
	eprintln!(
		"listings: {} places over {} orderings, {calls} listings, {} kept",
		out.len() + excluded.len(),
		obs.len(),
		out.len()
	);
	let held = (0..tiles.tiles.len())
		.map(|i| {
			let mut h = Held::default();
			for branches in &swept {
				h.of(Swept { tiles: &tiles.tiles, branches }.fetched(i));
			}
			h.out(queries.len())
		})
		.collect();
	Ok(Inventory {
		pois: out,
		excluded,
		obs,
		calls,
		held,
		tiles,
		swept,
	})
}

/// One query's listings, a branch per tile.
#[derive(Clone, Copy)]
struct Swept<'a> {
	tiles: &'a [Tile],
	branches: &'a [Branch],
}
impl Swept<'_> {
	/// An ended listing over tile `i` answers it.
	fn over(&self, i: usize) -> bool {
		let mut at = self.tiles[i].up;
		while let Some(t) = at {
			if self.branches[t].ended() {
				return true;
			}
			at = self.tiles[t].up;
		}
		false
	}

	/// Tile `i`'s listing as a pull at its level walks it into `f`, by its tile, or below 0 by those
	/// under it when it holds nothing and each of them is held.
	fn walk(&self, i: usize, f: &mut impl FnMut(&Branch, i8)) {
		let t = &self.tiles[i];
		match t.level < 0 && self.branches[i].fresh().is_none() && t.kids.iter().all(|&k| self.whole(k)) {
			true => t.kids.iter().for_each(|&k| self.walk(k, f)),
			false => f(&self.branches[i], t.level),
		}
	}

	/// When what answers tile `i` was fetched: the first held of it and each over it, or else every one
	/// under it, the oldest of them.
	fn fetched(&self, i: usize) -> Option<SystemTime> {
		let mut at = Some(i);
		while let Some(t) = at {
			if let Some(r) = self.branches[t].fresh() {
				return Some(r.at);
			}
			at = self.tiles[t].up;
		}
		self.under(i)
	}

	fn under(&self, i: usize) -> Option<SystemTime> {
		match (self.branches[i].fresh(), self.tiles[i].kids.as_slice()) {
			(Some(r), _) => Some(r.at),
			(None, []) => None,
			(None, kids) => kids.iter().map(|&k| self.under(k)).collect::<Option<Vec<_>>>()?.into_iter().min(),
		}
	}

	/// Tile `i`'s listing is held, or every one under it is.
	fn whole(&self, i: usize) -> bool {
		let t = &self.tiles[i];
		self.branches[i].fresh().is_some() || (t.level < 0 && t.kids.iter().all(|&k| self.whole(k)))
	}
}

/// A listing over a tile, and over each of its quadrants where it holds less than all there is.
struct Branch {
	ask: Listing,
	node: Node,
	held: Option<Read>,
	kids: Vec<Branch>,
}
impl Branch {
	fn read(work: &Work, q: &str, country: Country, node: Node, level: i8) -> Result<Self> {
		let ask = Listing {
			term: q.to_owned(),
			around: Around::Tile(node.tile),
			language: country.language().to_owned(),
		};
		let held = Read::of(work, &Key::Listing(ask.clone()), Kind::Inventory)?;
		let kids = match (0..gmaps_scan_core::MAX_PRECISION).contains(&level) && held.is_some() && !held.as_ref().is_some_and(Read::ended) {
			true => quadrants(&node).into_iter().map(|n| Self::read(work, q, country, n, level + 1)).collect::<Result<_>>()?,
			false => Vec::new(),
		};
		Ok(Self { ask, node, held, kids })
	}

	fn each(&self, f: &mut impl FnMut(&Self)) {
		f(self);
		for k in &self.kids {
			k.each(f);
		}
	}

	/// Held since [`Work::since`].
	fn fresh(&self) -> Option<&Read> {
		self.held.as_ref().filter(|r| r.fresh)
	}

	/// Held since [`Work::since`], and all there is.
	fn ended(&self) -> bool {
		self.fresh().is_some_and(Read::ended)
	}

	/// Held since [`Work::since`] as a pull at `reach` asks it.
	fn whole(&self, reach: Reach) -> bool {
		self.fresh().is_some_and(|r| covers(&r.listed, reach.depth, Fields::Described))
	}

	/// What a pull at `reach` asks of this tile.
	fn ask(&self, reach: Reach) -> Ask {
		Ask::Listing {
			listing: self.ask.clone(),
			depth: reach.depth,
			fields: Fields::Described,
			node: Some(self.node),
		}
	}

	/// Whether a pull at `reach` asks this listing's quadrants.
	fn refines(&self, level: i8, reach: Reach) -> bool {
		let refines = level < reach.precision && self.whole(reach) && !self.ended();
		assert!(!refines || self.kids.len() == 4, "a listing cut short is read beneath");
		refines
	}

	fn asks(&self, level: i8, reach: Reach, kept: &[Bbox], out: &mut Vec<Ask>) {
		if self.ended() {
			return;
		}
		if !self.whole(reach) {
			return out.push(self.ask(reach));
		}
		if self.refines(level, reach) {
			self.kids.iter().filter(|b| wanted(&b.node, kept)).for_each(|b| b.asks(level + 1, reach, kept, out));
		}
	}

	/// Every listing a pull at `reach` may buy of it, each quadrant cut short to the precision.
	fn most(&self, level: i8, reach: Reach, kept: &[Bbox]) -> usize {
		if self.ended() {
			return 0;
		}
		let here = usize::from(!self.whole(reach));
		let below = match (level < reach.precision, self.fresh()) {
			(false, _) => 0,
			(true, None) if self.kids.is_empty() => quadrants(&self.node).iter().filter(|q| wanted(q, kept)).map(|q| unheld(q, level + 1, reach, kept)).sum(),
			(true, _) => self.kids.iter().filter(|b| wanted(&b.node, kept)).map(|b| b.most(level + 1, reach, kept)).sum(),
		};
		here + below
	}

	/// What a pull at `reach` pays for it if each listing is answered as it was: of what is held `since`
	/// only what is not, or else all of it. None when it was never answered.
	fn cost(&self, level: i8, reach: Reach, kept: &[Bbox], since: bool) -> Option<f64> {
		let r = self.held.as_ref()?;
		if since && self.ended() {
			return Some(0.);
		}
		let here = f64::from(u8::from(!(since && self.whole(reach))));
		let below: f64 = match level < reach.precision && r.listed.more {
			false => 0.,
			true => {
				assert_eq!(self.kids.len(), 4, "a listing cut short is read beneath");
				self.kids
					.iter()
					.filter(|b| wanted(&b.node, kept))
					.map(|b| b.cost(level + 1, reach, kept, since).unwrap_or(1.))
					.sum()
			}
		};
		Some(here + below)
	}
}

/// Every listing a pull at `reach` may buy of a tile at `level` nothing is held of.
fn unheld(node: &Node, level: i8, reach: Reach, kept: &[Bbox]) -> usize {
	1 + match level < reach.precision {
		true => quadrants(node).iter().filter(|q| wanted(q, kept)).map(|q| unheld(q, level + 1, reach, kept)).sum(),
		false => 0,
	}
}

/// Whether `node`'s tile covers one a pull asks.
fn wanted(node: &Node, kept: &[Bbox]) -> bool {
	kept.iter().any(|k| node.tile.covers(k))
}

/// Of one node's asks, how many are held and the oldest fetch among them.
#[derive(Clone, Copy, Default)]
pub(crate) struct Held {
	held: usize,
	oldest: Option<SystemTime>,
}
impl Held {
	pub(crate) fn of(&mut self, fetched: Option<SystemTime>) {
		if let Some(at) = fetched {
			self.held += 1;
			self.oldest = Some(self.oldest.map_or(at, |o| o.min(at)));
		}
	}

	pub(crate) fn out(self, asks: usize) -> HeldOut {
		HeldOut {
			asks,
			held: self.held,
			// a fetch dated before 1970 is a clock nobody has
			oldest_s: self.oldest.map(|at| at.duration_since(UNIX_EPOCH).expect("fetched after 1970").as_secs()),
		}
	}
}

/// A listing as held.
pub(crate) struct Read {
	pub listed: Listed,
	pub at: SystemTime,
	/// Fetched since [`Work::since`].
	pub fresh: bool,
}
impl Read {
	/// What is held under `key`, a fresh one served as `kind`.
	pub(crate) fn of(work: &Work, key: &Key, kind: Kind) -> Result<Option<Self>> {
		let Some((listed, at)) = work.listed(key)? else { return Ok(None) };
		let fresh = work.fresh(at);
		if fresh {
			work.record(kind, at);
		}
		Ok(Some(Self { listed, at, fresh }))
	}

	/// All there is: nothing behind the last place read.
	fn ended(&self) -> bool {
		!self.listed.more
	}
}
