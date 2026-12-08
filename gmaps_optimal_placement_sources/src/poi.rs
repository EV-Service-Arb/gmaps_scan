//! Competitor inventory: whoever is already selling the service in the area.
//!
//! ```text
//! a search over a tile, as held:
//!   ended (no page behind, short of 60) → answers the tile and every tile under it
//!   cut short (at the depth, or at 60)  → a finer pull asks its quadrants
//!   none                                → its first page is asked
//! a pull at precision p starts from the tiles of level min(p, 0), unless an ended one over them answers
//! them, or below 0 every tile under one is held: then from those
//! ```
use std::time::{SystemTime, UNIX_EPOCH};

use eyre::{Result, WrapErr, bail, ensure};
use gmaps_optimal_placement_core::{Ask, Category, HeldOut, MAX_DEPTH, Node, Reach, Searches, grid::Bbox, payload::Poi, trade_keyword};
use indexmap::IndexMap;

use crate::{
	Frame,
	lattice::{Tile, Tiles, quadrants},
	work::{Kind, Work},
};

/// Enterprise SKU: `rating`, `websiteUri` and `nationalPhoneNumber` each pull the mask up a tier.
/// The map displays all three.
const FIELDS: &str = "places.id,places.displayName,places.formattedAddress,places.location,places.rating,places.userRatingCount,\
	places.types,places.primaryType,places.primaryTypeDisplayName,places.businessStatus,places.websiteUri,places.nationalPhoneNumber,nextPageToken";
/// Of twenty each: what one text search will hand back.
const PAGES: usize = MAX_DEPTH as usize;
const PAGE: usize = 20;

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

/// What Places returned for one query, in the order it ranked them. Both the tiled inventory sweep
/// and the probe produce these; the fit reads nothing else.
#[derive(Clone, Debug)]
pub struct Ranking {
	pub from: Region,
	pub term: String,
	pub ids: Vec<String>,
}

/// Where the search was asked from, which is what says who could have been returned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Region {
	/// `locationRestriction`: a hard filter with nobody standing in it. Distance is not defined,
	/// and a coefficient fitted on it would be measuring the tiling.
	Tile(Bbox),
	/// `locationBias`: a searcher at [lat, lon], and a radius the ranking may reach past.
	Node([f64; 2], f64),
}

/// The competitors, every ordering the searches that found them handed back, and what each search
/// holds over every tile.
pub struct Inventory {
	pub pois: Vec<Poi>,
	/// What Excluded dropped in the frame, each filed under the tier its search would have given it.
	pub excluded: Vec<Poi>,
	pub obs: Vec<Ranking>,
	/// Pages this was answered with: what a pull asks again, if every tile fills as it did.
	pub calls: usize,
	/// Of each level-0 node's searches, those held over it.
	pub held: Vec<HeldOut>,
	tiles: Tiles,
	/// Per query, per tile.
	swept: Vec<Vec<Branch>>,
}
impl Inventory {
	/// What a pull at `reach` buys next: whether a page or a quadrant is behind a search is known only
	/// once it is answered, so a pull asks again until none is lacking.
	pub fn asks(&self, reach: Reach) -> Result<Vec<Ask>> {
		let mut out = Vec::new();
		for (q, i) in self.roots(reach)? {
			q.walk(i, &mut |b, level| b.asks(level, reach, &mut out));
		}
		Ok(out)
	}

	/// What a pull at `reach` costs: what this round asks, what is expected, and the most it can.
	pub fn quote(&self, reach: Reach) -> Result<Searches> {
		let roots = self.roots(reach)?;
		let mut at_most = 0;
		for &(q, i) in &roots {
			q.walk(i, &mut |b, level| at_most += b.most(level, reach));
		}
		// each root's: what this pull pays, and what asking it whole does; none when nothing of it was ever answered
		let costs: Vec<Option<(f64, f64)>> = roots
			.iter()
			.map(|&(q, i)| {
				let mut cost = Some((0., 0.));
				q.walk(i, &mut |b, level| {
					cost = match (cost, b.cost(level, reach, true), b.cost(level, reach, false)) {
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
			first: self.asks(reach)?.len(),
			expected,
			at_most,
		})
	}

	/// Each query's tiles a pull at `reach` starts from: those at its level that no ended search over
	/// them answers.
	fn roots(&self, reach: Reach) -> Result<Vec<(Swept<'_>, usize)>> {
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
			.flat_map(|q| (0..q.tiles.len()).filter(move |&i| q.tiles[i].level == level && !q.over(i)).map(move |i| (q, i)))
			.collect())
	}
}

/// The sweep, out of what the work dir and the queries cache hold. A pairing nobody ever harvested
/// yields nothing, which is how a refit reads evidence without turning into a purchase.
///
/// A place is a competitor of the first tier whose search found it ([`queries`]), unless its name
/// holds an excluded word or its primary type is an excluded one: then it is [`Inventory::excluded`]. Places shows no Business Profile
/// category, so which search found a place is all that says what it is filed under. Every tile's
/// answer is read, whatever its level; an ordering is only ever one as Google handed it back.
pub fn cached(category: &Category, tiles: Tiles, frame: &Frame, work: &Work) -> Result<Inventory> {
	let tiers = tiers(category)?;
	let queries = queries(category)?;
	let start = work.calls(Kind::Inventory);
	// each place, when it was last seen, and the tier of the first search that found it
	let mut raw: IndexMap<String, (serde_json::Value, SystemTime, usize)> = IndexMap::new();
	let (mut obs, mut swept) = (Vec::new(), Vec::new());
	for (q, tier) in &queries {
		let (before, spent) = (raw.len(), work.calls(Kind::Inventory));
		let branches: Vec<Branch> = tiles
			.tiles
			.iter()
			.map(|t| Branch::read(work, q, t.node, t.level))
			.collect::<Result<_>>()
			.wrap_err_with(|| format!("sweeping {q:?}"))?;
		for b in &branches {
			b.each(&mut |b| {
				let fresh: Vec<&Page> = b.s.pages.iter().take_while(|p| p.fresh).collect();
				// an ordering of nothing identifies nothing, and it is also what a tile that was never harvested looks like
				if fresh.iter().all(|p| p.hits.is_empty()) {
					return;
				}
				obs.push(Ranking {
					from: Region::Tile(b.node.tile),
					term: q.clone(),
					ids: fresh.iter().flat_map(|p| p.hits.iter().map(|(id, _)| id.clone())).collect(),
				});
				// the freshest answer naming a place is what it is known as of
				for p in fresh {
					for (id, v) in &p.hits {
						raw.entry(id.clone()).and_modify(|e| e.1 = e.1.max(p.at)).or_insert((v.clone(), p.at, *tier));
					}
				}
			});
		}
		swept.push(branches);
		// new, not returned: the queries overlap by design, and what the eighth one adds over the seven
		// before it is what says whether it earns its calls
		eprintln!("  {q:?}: {} new of {} calls, {} orderings", raw.len() - before, work.calls(Kind::Inventory) - spent, obs.len(),);
	}
	let calls = work.calls(Kind::Inventory) - start;
	if let Some(a) = work.age(Kind::Inventory) {
		eprintln!("places: served from cache, {a}");
		if a.stale {
			eprintln!("  past `age.inventory` — shops have opened and closed since. A pull re-asks, and costs a day's quota");
		}
	}
	let (mut out, mut excluded) = (Vec::new(), Vec::new());
	for (id, (p, at, tier)) in &raw {
		match p["businessStatus"].as_str() {
			None | Some("OPERATIONAL") => {}
			Some(_) => continue,
		}
		let Some(name) = p["displayName"]["text"].as_str() else {
			bail!("Places result {id} has no display name: {p}")
		};
		let primary = p["primaryType"].as_str().unwrap_or_default(); // Places omits it for a place it typed as nothing
		let folded = name.to_lowercase();
		let dropped = category.excluded.words.iter().any(|w| folded.contains(w.as_str())) || category.excluded.types.iter().any(|t| t == primary);
		let (lat, lng) = (p["location"]["latitude"].as_f64(), p["location"]["longitude"].as_f64());
		let (Some(lat), Some(lng)) = (lat, lng) else {
			bail!("Places result {name:?} has no location: {p}")
		};
		// a tile reaches past the frame, and what it found there is someone else's map
		if !frame.contains([lat, lng]) {
			continue;
		}
		let poi = Poi {
			id: id.clone(),
			name: name.to_owned(),
			addr: p["formattedAddress"].as_str().unwrap_or_default().to_owned(),
			lat,
			lng,
			rating: p["rating"].as_f64(),
			n_rev: p["userRatingCount"].as_f64().unwrap_or(0.), // Places omits the count at zero reviews
			kind: primary.to_owned(),
			kind_label: p["primaryTypeDisplayName"]["text"].as_str().unwrap_or_default().to_owned(),
			web: p["websiteUri"].as_str().unwrap_or_default().to_owned(),
			tel: p["nationalPhoneNumber"].as_str().unwrap_or_default().to_owned(),
			tier: tiers[*tier].0.clone(),
			fetched_s: at.duration_since(UNIX_EPOCH).wrap_err("a cached answer is dated before 1970")?.as_secs(),
		};
		match dropped {
			true => excluded.push(poi),
			false => out.push(poi),
		}
	}
	out.sort_by(|a, b| b.n_rev.total_cmp(&a.n_rev));
	eprintln!("places: {} raw over {} searches, {calls} calls, {} kept", raw.len(), obs.len(), out.len());
	let held = (0..tiles.tiles.iter().take_while(|t| t.level == 0).count())
		.map(|i| {
			let mut h = Held::default();
			for branches in &swept {
				// the first held of the tile and each over it
				let mut at = Some(i);
				let mut fetched = None;
				while let Some(t) = at {
					if let Some(p) = branches[t].s.pages.first().filter(|p| p.fresh) {
						fetched = Some(p.at);
						break;
					}
					at = tiles.tiles[t].up;
				}
				h.of(fetched);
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

/// One query's searches, a branch per tile.
#[derive(Clone, Copy)]
struct Swept<'a> {
	tiles: &'a [Tile],
	branches: &'a [Branch],
}
impl Swept<'_> {
	/// An ended search over tile `i` answers it.
	fn over(&self, i: usize) -> bool {
		let mut at = self.tiles[i].up;
		while let Some(t) = at {
			let s = &self.branches[t].s;
			if s.ended(s.fresh()) {
				return true;
			}
			at = self.tiles[t].up;
		}
		false
	}

	/// Tile `i`'s search as a pull at its level walks it into `f`, by its tile, or below 0 by those
	/// under it when it holds nothing and each of them is held.
	fn walk(&self, i: usize, f: &mut impl FnMut(&Branch, i8)) {
		let t = &self.tiles[i];
		match t.level < 0 && self.branches[i].s.fresh() == 0 && t.kids.iter().all(|&k| self.whole(k)) {
			true => t.kids.iter().for_each(|&k| self.walk(k, f)),
			false => f(&self.branches[i], t.level),
		}
	}

	/// Tile `i`'s search is held, or every one under it is.
	fn whole(&self, i: usize) -> bool {
		let t = &self.tiles[i];
		self.branches[i].s.fresh() > 0 || (t.level < 0 && t.kids.iter().all(|&k| self.whole(k)))
	}
}

/// A search over a tile, and over each of its quadrants where it holds less than all there is.
struct Branch {
	node: Node,
	s: Search,
	kids: Vec<Branch>,
}
impl Branch {
	fn read(work: &Work, q: &str, node: Node, level: i8) -> Result<Self> {
		let s = search_text(work, &ask(q, node.tile), node, FIELDS, PAGES, Kind::Inventory)?;
		let kids = match (0..gmaps_optimal_placement_core::MAX_PRECISION).contains(&level) && !s.pages.is_empty() && !s.ended(s.fresh()) {
			true => quadrants(&node).into_iter().map(|n| Self::read(work, q, n, level + 1)).collect::<Result<_>>()?,
			false => Vec::new(),
		};
		Ok(Self { node, s, kids })
	}

	fn each(&self, f: &mut impl FnMut(&Self)) {
		f(self);
		for k in &self.kids {
			k.each(f);
		}
	}

	/// Whether a pull at `reach` asks this search's quadrants once it holds `k` pages of it.
	fn refines(&self, level: i8, reach: Reach, k: usize) -> bool {
		let refines = level < reach.precision && k > 0 && !self.s.ended(k) && (k >= pages(reach) || self.s.after(k).is_none());
		assert!(!refines || self.kids.len() == 4, "a search cut short is read beneath");
		refines
	}

	fn asks(&self, level: i8, reach: Reach, out: &mut Vec<Ask>) {
		let k = self.s.fresh();
		if self.s.ended(k) {
			return;
		}
		if k < pages(reach)
			&& let Some(a) = self.s.after(k)
		{
			return out.push(a.clone());
		}
		if self.refines(level, reach, k) {
			self.kids.iter().for_each(|b| b.asks(level + 1, reach, out));
		}
	}

	/// Every page a pull at `reach` may buy of it, each quadrant cut short to the precision.
	fn most(&self, level: i8, reach: Reach) -> usize {
		let (k, d) = (self.s.fresh(), pages(reach));
		if self.s.ended(k) {
			return 0;
		}
		let here = match self.s.after(k) {
			Some(_) => d.saturating_sub(k),
			None => 0,
		};
		let below = match (level < reach.precision, k) {
			(false, _) => 0,
			(true, 0) if self.kids.is_empty() => 4 * unheld(level + 1, reach),
			(true, _) => self.kids.iter().map(|b| b.most(level + 1, reach)).sum(),
		};
		here + below
	}

	/// What a pull at `reach` pays for it if each search is answered as it was: of what is held `since`
	/// only what is not, or else all of it. None when it was never answered.
	fn cost(&self, level: i8, reach: Reach, since: bool) -> Option<f64> {
		let (n, d) = (self.s.pages.len(), pages(reach));
		if n == 0 {
			return None;
		}
		let k = if since { self.s.fresh() } else { 0 };
		if self.s.ended(k) {
			return Some(0.);
		}
		let paged = n.min(d);
		// a page behind is known of, and what is behind that is not
		let more = usize::from(n < d && self.s.behind.is_some());
		let here = (paged - k.min(paged) + more) as f64;
		let refines = level < reach.precision && (self.refines(level, reach, k) || (n >= d && !self.s.ended(n)));
		let below: f64 = match refines {
			false => 0.,
			true => {
				assert_eq!(self.kids.len(), 4, "a search cut short is read beneath");
				self.kids.iter().map(|b| b.cost(level + 1, reach, since).unwrap_or(1.)).sum()
			}
		};
		Some(here + below)
	}
}

fn pages(reach: Reach) -> usize {
	reach.depth.map_or(PAGES, usize::from)
}

/// Every page a pull at `reach` may buy of a tile at `level` nothing is held of.
fn unheld(level: i8, reach: Reach) -> usize {
	pages(reach)
		+ match level < reach.precision {
			true => 4 * unheld(level + 1, reach),
			false => 0,
		}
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

/// One search, page by page as held.
pub(crate) struct Search {
	pub pages: Vec<Page>,
	/// The page behind the last held: the first when none is; none past the last Places hands back.
	pub behind: Option<Ask>,
}
impl Search {
	/// Pages held since [`Work::since`]: the first of them, since each is asked with the one before's token.
	pub fn fresh(&self) -> usize {
		self.pages.iter().take_while(|p| p.fresh).count()
	}

	/// The page after the first `k`.
	pub fn after(&self, k: usize) -> Option<&Ask> {
		match self.pages.get(k) {
			Some(p) => Some(&p.ask),
			None => self.behind.as_ref().filter(|_| k == self.pages.len()),
		}
	}

	/// Its first `k` pages are all there is: none behind the last, which is short of the most Places
	/// hands back.
	pub fn ended(&self, k: usize) -> bool {
		k > 0 && !self.pages[k - 1].more && !(k == PAGES && self.pages[k - 1].hits.len() == PAGE)
	}
}

pub(crate) struct Page {
	pub ask: Ask,
	/// In rank order: each place's id and its answer.
	pub hits: Vec<(String, serde_json::Value)>,
	pub at: SystemTime,
	/// Fetched since [`Work::since`], as was every page before it.
	pub fresh: bool,
	/// A page is behind it.
	pub more: bool,
}

/// One text search, paged, in rank order, out of what the work dir's `Held` holds, to `pages`. The
/// body and the field mask are the caller's, because they are what decides the SKU.
pub(crate) fn search_text(work: &Work, body: &serde_json::Value, node: Node, mask: &str, pages: usize, kind: Kind) -> Result<Search> {
	let mut out: Vec<Page> = Vec::new();
	let mut token: Option<String> = None;
	while out.len() < pages {
		let mut body = body.clone();
		if let Some(t) = &token {
			body["pageToken"] = serde_json::Value::String(t.clone());
		}
		body.sort_all_objects(); // the cache's key is this string: a consumer's `serde_json/preserve_order` must not move it
		let ask = Ask {
			mask: mask.to_owned(),
			body: serde_json::to_string(&body)?,
			node,
		};
		let Some((res, at)) = work.answer(&ask)? else {
			return Ok(Search { pages: out, behind: Some(ask) });
		};
		let fresh = work.fresh(at) && out.iter().all(|p| p.fresh);
		if fresh {
			work.record(kind, at);
		}
		if let Some(e) = res.get("error") {
			bail!("Places text search {}: {e}", body["textQuery"]);
		}
		let mut hits = Vec::new();
		for p in res["places"].as_array().into_iter().flatten() {
			let id = p["id"].as_str().ok_or_else(|| eyre::eyre!("Places returned a result without an id: {p}"))?;
			hits.push((id.to_owned(), p.clone()));
		}
		token = res["nextPageToken"].as_str().map(str::to_owned);
		out.push(Page {
			ask,
			hits,
			at,
			fresh,
			more: token.is_some(),
		});
		if token.is_none() {
			break;
		}
	}
	Ok(Search { pages: out, behind: None })
}

/// The first page of `query` over a node's tile, which is also its cache key.
fn ask(query: &str, tile: Bbox) -> serde_json::Value {
	// the cache key is the body verbatim, so a tile's corners may not be re-associated
	let rect = serde_json::json!({
		"low":  {"latitude": tile.lat[0], "longitude": tile.lon[0]},
		"high": {"latitude": tile.lat[1], "longitude": tile.lon[1]},
	});
	serde_json::json!({"textQuery": query, "pageSize": 20, "locationRestriction": {"rectangle": rect}})
}
