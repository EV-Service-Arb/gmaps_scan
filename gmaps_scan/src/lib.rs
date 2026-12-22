#![doc = include_str!("../README.md")]

pub mod pull;
#[cfg(feature = "testing")]
pub mod testing;

use std::sync::atomic::{AtomicUsize, Ordering};

use eyre::{Result, WrapErr, bail, ensure};
use gmaps_scan_core::{
	Area, Around, Ask, Category, Column, Country, Definition, Expr, LatLng, Layer, LayerOut, MAX_PRECISION, Model, Node, NodeOut, Notice, Payload, Poi, PoiOut, Reach, SamplingOut, Scale,
	Searches, TierOut,
	grid::Bbox,
	model::CUTOFF,
	payload,
	postal::Postal,
	rank::{self, Biz, Feats, Rank, Shop},
};
pub use gmaps_scan_sources::{Answered, Held, Ranking, Work, scan};
use gmaps_scan_sources::{
	Frame, GridSource, Ground, Lattice, grid, harvest,
	lattice::{self, Tiles},
	poi, probe,
};
use schemars::JsonSchema;
use serde::Deserialize;

const EMPTY: &str = "No competitor is on this map, and nothing that reads one is offered.";

/// One page of Places results. Past it the probe saw nothing, which is the same thing as a business
/// it never returned, so the observed field zeroes there rather than going missing.
const CAP: usize = 20;

/// A country's base: the grid, and the columns and layers every trade there shares. Compiled in per
/// [`Country`], from `bases/`; a base may not name a trade (docs/ARCHITECTURE.md, Invariants).
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Base {
	pub country: Country,
	pub grid: GridSpec,
	/// Columns the source does not publish, evaluated in order over the ones it does. Later entries
	/// may read earlier ones, so this is a list.
	#[serde(rename = "column")]
	pub columns: Vec<Column>,
	#[serde(rename = "layer")]
	pub layers: Vec<Layer>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GridSpec {
	pub source: GridSource,
	pub vintage: u16,
}

/// A definition over its country's base, ready to build. No category is the identity of the
/// application: the area's base alone is already a study, and the one that costs nothing to build.
pub struct Study {
	def: Definition,
	/// The definition's: `<trade>·<CC>·<slug>`.
	name: String,
	grid: GridSpec,
	/// The base's, then the category's demand columns.
	columns: Vec<Column>,
	/// The base's heat layers, then the category's.
	layers: Vec<Layer>,
}
impl Study {
	/// The circle drawn and the nodes asked from.
	fn sampled(&self, work: &Work) -> Result<Sampled> {
		let Ground { frame, lattice } = lattice::ground(&self.def, self.grid.source, self.grid.vintage, work)?;
		let tiles = lattice.covering(&frame, work)?;
		let nodes: Vec<Node> = tiles.tiles.iter().take_while(|t| t.level == 0).map(|t| t.node).collect();
		ensure!(!nodes.is_empty(), "{} stands on no node of its lattice", self.name);
		Ok(Sampled { frame, lattice, nodes, tiles })
	}

	/// Fails on the first expression that does not hold against the source's columns, before any
	/// POI call is made.
	fn cells(&self, nodes: &[Node], work: &Work) -> Result<Cells> {
		let bbox = nodes
			.iter()
			.map(|n| n.tile)
			.reduce(|a, b| Bbox {
				lat: [a.lat[0].min(b.lat[0]), a.lat[1].max(b.lat[1])],
				lon: [a.lon[0].min(b.lon[0]), a.lon[1].max(b.lon[1])],
			})
			.expect("a study stands on a node");
		let mut grid = grid::load(self.grid.source, self.grid.vintage, bbox, work)?;
		grid.retain(|c| nodes.iter().any(|n| n.tile.contains(c.centre())));
		ensure!(!grid.is_empty(), "no cell's centre falls inside {}", self.name);
		let n = grid.len();

		for c in &self.columns {
			ensure!(!grid.columns.contains_key(&c.name), "derived column {:?} is already published by the source", c.name);
			let values = Expr::parse(&c.expr)?.eval_column(&grid.columns, n).wrap_err_with(|| format!("derived column {:?}", c.name))?;
			grid.columns.insert(c.name.clone(), values);
		}

		let demand = self
			.def
			.category
			.as_ref()
			.and_then(|c| c.demand.as_ref())
			.map(|d| Expr::parse(&d.expr)?.eval_column(&grid.columns, n).wrap_err("the category's demand"))
			.transpose()?;
		let layers = self
			.layers
			.iter()
			.map(|l| {
				let values = Expr::parse(&l.expr)?.eval_column(&grid.columns, n).wrap_err_with(|| format!("layer {:?}", l.name))?;
				Ok(LayerOut {
					name: l.name.clone(),
					note: l.note.clone(),
					scale: l.scale,
					values: round(values, 3),
				})
			})
			.collect::<Result<Vec<_>>>()?;
		Ok(Cells { grid, demand, layers })
	}

	/// The Places searches a pull of this study at `reach` buys next; none for an area on its own.
	/// Whether a page or a quadrant is behind one is known only once it is answered, so a pull asks
	/// again until none is lacking.
	pub fn asks(&self, work: &Work, reach: Reach) -> Result<Vec<Ask>> {
		reach.check()?;
		self.keep(work)?;
		let Some(c) = &self.def.category else { return Ok(Vec::new()) };
		let s = self.sampled(work)?;
		let kept = self.kept(&s, reach, work)?;
		poi::cached(c, s.tiles, work)?.asks(reach, &kept)
	}

	/// What a pull of this study at `reach` buys, as [`asks`](Self::asks) does.
	pub fn quote(&self, work: &Work, reach: Reach) -> Result<Searches> {
		reach.check()?;
		let Some(c) = &self.def.category else {
			return Ok(Searches {
				first: 0,
				expected: Some(0.),
				at_most: 0,
			});
		};
		let s = self.sampled(work)?;
		let kept = self.kept(&s, reach, work)?;
		poi::cached(c, s.tiles, work)?.quote(reach, &kept)
	}

	/// How its category files what is held, and what a pull at `reach` lacks: a preview, so the
	/// definition is not kept for `fit`.
	pub fn filing(&self, work: &Work, reach: Reach) -> Result<gmaps_scan_core::Filing> {
		let c = self
			.def
			.category
			.as_ref()
			.ok_or_else(|| eyre::eyre!("{} is an area on its own, with nothing to file", self.name))?;
		let s = self.sampled(work)?;
		let kept = self.kept(&s, reach, work)?;
		let inv = poi::cached(c, s.tiles, work)?;
		Ok(gmaps_scan_core::Filing {
			tiers: poi::tiers(c)?.into_iter().map(|(name, weight)| TierOut { name, weight }).collect(),
			lacking: inv.quote(reach, &kept)?,
			competitors: inv.pois,
			excluded: inv.excluded,
		})
	}

	/// The postal codes its cells' communes are filed under: each one's communes, outline, and the
	/// demand its cells put in them. France's alone: no other grid here names a commune.
	pub fn postal(&self, work: &Work) -> Result<Postal> {
		ensure!(
			self.grid.source == GridSource::InseeFilosofi200m,
			"{} is on the {:?} grid, which files no cell under a postal code",
			self.name,
			self.grid.source
		);
		let s = self.sampled(work)?;
		let cells = self.cells(&s.nodes, work)?;
		let places: Vec<String> = cells.grid.cells.iter().map(|c| c.code.clone()).collect();
		let communes = grid::postal_communes(&places.iter().cloned().collect(), work)?;
		gmaps_scan_core::postal::postal(&places, cells.demand.as_deref(), &communes)
	}

	/// Out of what is held: a study whose searches are not all there opens on what is, and its notice
	/// says how many it lacks at least.
	pub fn build(&self, work: &Work) -> Result<Payload> {
		self.keep(work)?;
		let s = self.sampled(work)?;
		let cells = self.cells(&s.nodes, work)?;
		let n = cells.grid.len();
		let mut ring = Vec::with_capacity(n * 8);
		for c in &cells.grid.cells {
			for p in c.ring {
				// 5 decimals is ~1 m: below the cell size, and a third of the file size of full f64
				ring.push(round1(p[0], 5));
				ring.push(round1(p[1], 5));
			}
		}
		let Sampled { frame, lattice, nodes, tiles } = s;
		let levels: Vec<i8> = tiles.tiles.iter().map(|t| t.level).collect();
		let mut sampling = SamplingOut {
			step_m: lattice.step_m(),
			bias_m: lattice.bias_m(),
			levels: (-MAX_PRECISION..=MAX_PRECISION)
				.map(|p| {
					let at = level(&tiles, p);
					let demand = demand(&cells, &at);
					at.iter()
						.enumerate()
						.map(|(i, n)| NodeOut {
							at: n.at,
							tile: n.tile,
							demand: demand.as_ref().map(|d| d[i]),
							held: None,
						})
						.collect()
				})
				.collect(),
		};
		let s = Sampled {
			frame,
			lattice,
			nodes,
			tiles: Vec::new().into(),
		};
		let grid = Model::try_new(Payload {
			name: self.name.clone(),
			center: s.frame.center,
			radius_m: s.frame.radius_m,
			zoom: s.frame.zoom(),
			ring,
			place: cells.grid.cells.iter().map(|c| c.place.clone()).collect(),
			imputed: cells.grid.cells.iter().map(|c| u8::from(c.imputed)).collect(),
			layers: Vec::new(),
			sampling: sampling.clone(),
			trade: None,
			notice: None,
		})?;
		let (trade, notice) = match &self.def.category {
			None => (None, None),
			Some(c) => {
				let inv = poi::cached(c, tiles, work)?;
				let asked = probe::cached(work, &plan(c, &s))?;
				for p in -MAX_PRECISION..=0 {
					let held = inv.held.iter().zip(&levels).filter(|(_, l)| **l == p).map(|(h, _)| h);
					let at = &mut sampling.levels[usize::try_from(p + MAX_PRECISION).expect("a level is within the precisions")];
					assert_eq!(at.len(), held.clone().count(), "level {p} is the sweep's own tiles");
					for (n, h) in at.iter_mut().zip(held) {
						n.held = Some(h.clone());
					}
				}
				let missing: usize = sampling.level(0).iter().map(|n| n.held.as_ref().expect("set above")).map(|h| h.asks - h.held).sum();
				let notice = (missing > 0).then(|| Notice {
					text: match inv.pois.len() {
						0 => format!("{missing} of the listings this study is built from hold nothing, and a pull buys them. {EMPTY}"),
						n => format!(
							"{missing} of the listings this study is built from hold nothing, and a pull buys them. The {n} competitors on this map are the part of the sweep that is."
						),
					},
					missing: Some(missing),
				});
				let trade = match (notice.is_some(), inv.pois.is_empty()) {
					(true, true) => None,
					_ => Some(billed(c, &cells, &grid, inv, &s.nodes, &probe::orderings(asked))?),
				};
				(trade, notice)
			}
		};
		let mut layers = Vec::new();
		if let Some(n) = &notice {
			eprintln!("{}: {}", self.name, n.text);
		}
		if trade.is_none()
			&& let Some(d) = self.def.category.as_ref().and_then(|c| c.demand.as_ref())
		{
			// the demand surface is the category's expression over the archive and was evaluated before
			// the first call, so it is the one thing a refusal does not take away. First, so the map opens
			// on it rather than on whatever the base happened to list
			layers.push(LayerOut {
				name: "Demand".to_owned(),
				note: d.expr.clone(),
				scale: Scale::Percentile,
				values: round(cells.demand.clone().expect("evaluated off the same category"), 3),
			});
		}
		layers.extend(cells.layers);
		Ok(Payload {
			layers,
			sampling,
			trade,
			notice,
			..grid.payload
		})
	}

	/// The tiles at `reach`'s precision a pull asks of: those its cut keeps, of the category's demand.
	fn kept(&self, s: &Sampled, reach: Reach, work: &Work) -> Result<Vec<Bbox>> {
		let at = level(&s.tiles, reach.precision);
		let demand = match reach.cut {
			0 => None,
			_ => demand(&self.cells(&s.nodes, work)?, &at),
		};
		Ok(match demand {
			None => at.iter().map(|n| n.tile).collect(),
			Some(d) => at.iter().zip(reach.kept(&d)).filter(|(_, k)| *k).map(|(n, _)| n.tile).collect(),
		})
	}

	/// The definition, under the work dir's `studies/<id>.json`: what `fit` harvests, whichever host
	/// built it. Renamed into place, so a reader never sees half a definition.
	fn keep(&self, work: &Work) -> Result<()> {
		static PARTS: AtomicUsize = AtomicUsize::new(0);
		let dir = work.path().join("studies");
		std::fs::create_dir_all(&dir).wrap_err_with(|| format!("creating {}", dir.display()))?;
		let sha = self.def.id();
		let (path, part) = (
			dir.join(format!("{sha}.json")),
			dir.join(format!("{sha}.{}.{}.part", std::process::id(), PARTS.fetch_add(1, Ordering::Relaxed))),
		);
		std::fs::write(&part, serde_json::to_vec(&self.def.clone().canonical())?).wrap_err_with(|| format!("writing {}", part.display()))?;
		std::fs::rename(&part, &path).wrap_err_with(|| format!("keeping {}", path.display()))
	}
}

/// What is held of how Google orders competitors in one area's frame, for a fit to read.
pub struct Evidence {
	pub shops: Vec<Shop>,
	/// Administrative labels in the frame.
	pub places: Vec<String>,
	pub rankings: Vec<Ranking>,
}

/// Every ordering `work`'s [`Held`] holds, each read off its own request, in the context of the
/// smallest of `areas`' frames holding where it was asked from: each read once. Out of what is held,
/// so it costs nothing.
pub fn harvest(areas: &[Area], work: &Work) -> Result<Vec<Evidence>> {
	let held = harvest::held(work)?;
	let mut framed: Vec<(Frame, Vec<String>)> = Vec::new();
	for area in areas {
		let study = load(&Definition { area: area.clone(), category: None })?;
		let Ground { frame, .. } = lattice::ground(&study.def, study.grid.source, study.grid.vintage, work)?;
		if framed.iter().any(|(f, _)| *f == frame) {
			continue;
		}
		let grid = grid::load(study.grid.source, study.grid.vintage, frame.bbox(), work)?;
		let places = grid.cells.iter().filter(|c| frame.contains(c.centre())).map(|c| c.place.clone()).collect();
		framed.push((frame, places));
	}
	let mut rankings: Vec<Vec<Ranking>> = vec![Vec::new(); framed.len()];
	let (all, mut outside) = (held.rankings.len(), 0);
	for r in held.rankings {
		let at = match r.from {
			Around::Tile(b) => [(b.lat[0] + b.lat[1]) / 2., (b.lon[0] + b.lon[1]) / 2.],
			Around::Near { at, .. } => at,
		};
		match (0..framed.len())
			.filter(|&i| framed[i].0.contains(at))
			.min_by(|&a, &b| framed[a].0.radius_m.total_cmp(&framed[b].0.radius_m))
		{
			Some(i) => rankings[i].push(r),
			None => outside += 1,
		}
	}
	eprintln!("{all} orderings held, {outside} of them asked outside every area");
	Ok(framed
		.into_iter()
		.zip(rankings)
		.filter(|(_, r)| !r.is_empty())
		.map(|((frame, places), rankings)| Evidence {
			shops: held.shops.iter().filter(|s| frame.contains([s.lat, s.lng])).cloned().collect(),
			places,
			rankings,
		})
		.collect())
}

/// A definition over its country's base, the area on top, then the category's demand columns and
/// layers after the base's.
pub fn load(def: &Definition) -> Result<Study> {
	def.check()?;
	let country = def.area.country();
	let base = base(country)?;
	let name = def.name();
	if base.layers.is_empty() {
		bail!("{name}: the base for {country} declares no [[layer]]");
	}
	let (mut columns, mut layers) = (base.columns, base.layers);
	if let Some(d) = def.category.as_ref().and_then(|c| c.demand.as_ref()) {
		columns.extend(d.columns.iter().cloned());
		layers.extend(d.layers.iter().cloned());
	}
	Ok(Study {
		def: def.clone(),
		name,
		grid: base.grid,
		columns,
		layers,
	})
}

/// Every place an [`Area::City`](gmaps_scan_core::Area::City) can be in `country`: its
/// code, its name and how many live in it.
pub fn communes(country: Country, work: &Work) -> Result<Vec<(String, String, u64)>> {
	let g = base(country)?.grid;
	grid::communes(g.source, g.vintage, work)
}

/// The place code an [`Area::City`](gmaps_scan_core::Area::City) at `at` is: the grid's
/// place of the inhabited cell nearest it.
pub fn place_at(country: Country, at: LatLng, work: &Work) -> Result<String> {
	let g = base(country)?.grid;
	grid::place_at(g.source, g.vintage, [at.lat, at.lng], work)
}

fn base(country: Country) -> Result<Base> {
	let base: Base = toml::from_str(match country {
		Country::FR => include_str!("../bases/FR.toml"),
		Country::US => include_str!("../bases/US.toml"),
	})
	.wrap_err_with(|| format!("the compiled-in base for {country}"))?;
	assert_eq!(base.country, country, "bases/{country}.toml is the base for {}", base.country);
	Ok(base)
}

/// What a study frames and asks from: its lattice's nodes, and every tile its sweep asks.
struct Sampled {
	frame: Frame,
	lattice: Lattice,
	nodes: Vec<Node>,
	tiles: Tiles,
}

/// Level `p`'s tiles: to 0 the sweep's own, above it each of 0's quadrants, `p` deep.
fn level(tiles: &Tiles, p: i8) -> Vec<Node> {
	let own: Vec<Node> = tiles.tiles.iter().filter(|t| t.level == p.min(0)).map(|t| t.node).collect();
	(0..p).fold(own, |at, _| at.iter().flat_map(lattice::quadrants).collect())
}

/// What the category's demand sums to over the cells whose centre is in each tile; none without one.
fn demand(cells: &Cells, tiles: &[Node]) -> Option<Vec<f64>> {
	let d = cells.demand.as_ref()?;
	Some(
		tiles
			.iter()
			.map(|n| cells.grid.cells.iter().zip(d).filter(|(c, _)| n.tile.contains(c.centre())).map(|(_, v)| v).sum())
			.collect(),
	)
}

/// One listing per node and weighted term, near the node, at the lattice's bias.
fn plan(c: &Category, s: &Sampled) -> Vec<Ask> {
	let country: Country = c.country.parse().expect("a studied category is of its area's country (Definition::check)");
	probe::plan(&s.nodes, &texts(&terms(c)), s.lattice.bias_m(), country.language())
}

/// The grid and everything derived from it. Everything up to, and not including, the billed part.
struct Cells {
	grid: gmaps_scan_core::Grid,
	/// `None` without a category that writes a demand.
	demand: Option<Vec<f64>>,
	layers: Vec<LayerOut>,
}

/// The billed half, over the inventory held. `grid` is the study with no trade on it yet.
fn billed(c: &Category, cells: &Cells, grid: &Model, inv: poi::Inventory, nodes: &[Node], probed: &[Ranking]) -> Result<payload::Trade> {
	let model = Rank::try_new(feats(&grid.payload.place, &inv.pois)?, rank::COEF)?;
	let terms = terms(c);
	// a study nobody has probed observes nothing, and the map offers no observed coverage layer
	let seen = observed(&inv.pois, &nodes.iter().map(|n| n.at).collect::<Vec<_>>(), probed, &terms);

	let kept: std::collections::HashSet<&str> = inv.pois.iter().map(|p| p.id.as_str()).collect();
	let mut queries: Vec<payload::QueryOut> = poi::queries(c)?
		.into_iter()
		.map(|(q, _)| {
			let hit: std::collections::HashSet<&str> = inv
				.obs
				.iter()
				.filter(|o| o.term == q)
				.flat_map(|o| o.ids.iter().map(String::as_str))
				.filter(|id| kept.contains(id))
				.collect();
			payload::QueryOut { text: q, hits: hit.len() }
		})
		.collect();
	queries.sort_by_key(|q| std::cmp::Reverse(q.hits));

	let mut pois: Vec<PoiOut> = inv
		.pois
		.into_iter()
		.zip(seen)
		.map(|(p, seen)| {
			let w = model.strength(&Biz::from(&p), &terms);
			PoiOut {
				poi: p,
				w,
				seen: match probed.is_empty() {
					true => Vec::new(),
					false => seen,
				},
			}
		})
		.collect();
	let tiers = poi::tiers(c)?;
	let tier: Vec<usize> = pois
		.iter()
		.map(|p| tiers.iter().position(|(n, _)| *n == p.poi.tier).expect("the sweep files every competitor under one of its tiers"))
		.collect();
	let divisors = rank::divisors(&tier, &pois.iter().map(|p| p.w).collect::<Vec<_>>(), tiers.len())?;
	ensure!(
		divisors[0].is_some(),
		"no competitor came back from {:?}'s own searches, which is the scale every other tier is read against",
		tiers[0].0
	);
	for (p, t) in pois.iter_mut().zip(tier) {
		p.w = round1(p.w / divisors[t].expect("a tier a competitor is in has a divisor"), 4);
	}
	let tiers: Vec<TierOut> = tiers.into_iter().map(|(name, weight)| TierOut { name, weight }).collect();
	Ok(payload::Trade {
		lambda_m: rank::LAMBDA_M,
		pressure: pressure(grid, &pois, &tiers, rank::LAMBDA_M),
		demand: c.demand.as_ref().map(|d| payload::Demand {
			note: d.expr.clone(),
			values: round(cells.demand.clone().expect("evaluated off the same category"), 3),
		}),
		tiers,
		terms: terms.into_iter().map(|(text, weight)| payload::TermOut { text, weight }).collect(),
		unweighted: c.keywords.iter().filter(|k| k.weight.is_none()).map(|k| k.text.clone()).collect(),
		queries,
		pois,
		searches: inv.calls,
	})
}

/// Competitor pressure, one per cell: Σ over the competitors within [`CUTOFF`] λ of weight × its
/// tier's weight × exp(−distance/λ).
fn pressure(grid: &Model, pois: &[PoiOut], tiers: &[TierOut], lambda_m: f64) -> Vec<f64> {
	let comps: Vec<([f64; 2], f64)> = pois
		.iter()
		.map(|p| {
			let tier = tiers.iter().find(|t| t.name == p.poi.tier).expect("the sweep files every competitor under one of its tiers");
			(grid.to_local([p.poi.lat, p.poi.lng]), p.w * tier.weight)
		})
		.collect();
	grid.c_lat
		.iter()
		.zip(&grid.c_lng)
		.map(|(&lat, &lng)| {
			let [x, y] = grid.to_local([lat, lng]);
			comps
				.iter()
				.map(|([cx, cy], w)| (w, (x - cx).hypot(y - cy)))
				.filter(|(_, d)| *d <= CUTOFF * lambda_m)
				.map(|(w, d)| w * (-d / lambda_m).exp())
				.sum()
		})
		.collect()
}

/// The category's keywords that weigh something: what a competitor is scored on and the probe asks.
fn terms(c: &Category) -> Vec<(String, f64)> {
	c.keywords.iter().filter_map(|k| Some((k.text.clone(), k.weight?))).collect()
}

fn texts(terms: &[(String, f64)]) -> Vec<String> {
	terms.iter().map(|(t, _)| t.clone()).collect()
}

fn feats(places: &[String], pois: &[payload::Poi]) -> Result<Feats> {
	let rated: Vec<f64> = pois.iter().filter_map(|p| p.rating).collect();
	ensure!(!rated.is_empty(), "no competitor carries a rating, so there is nothing to shrink towards");
	Feats::try_new(rated.iter().sum::<f64>() / rated.len() as f64, places)
}

fn round(v: Vec<f64>, places: i32) -> Vec<f64> {
	v.into_iter().map(|x| round1(x, places)).collect()
}

fn round1(x: f64, places: i32) -> f64 {
	let s = 10f64.powi(places);
	(x * s).round() / s
}

/// What the probe saw of every business, node by node: per business, one value per node, term
/// weights applied. Pure data — the probe asked each term from each node and Google answered, and
/// this is that answer with nothing added.
///
/// A business Google put at the top of the page counts for one and one it put off the page counts
/// for nothing, linearly between. That is a reading of position, not an estimate of anything: what
/// the field is for is the *shape* of a competitor's reach, which is lumpy in a way no radial decay
/// can be.
fn observed(pois: &[Poi], nodes: &[[f64; 2]], rankings: &[Ranking], terms: &[(String, f64)]) -> Vec<Vec<f64>> {
	let mut out = vec![vec![0.; nodes.len()]; pois.len()];
	let total: f64 = terms.iter().map(|(_, w)| w).sum();
	if total <= 0. {
		return out;
	}
	let by_id: std::collections::HashMap<&str, usize> = pois.iter().enumerate().map(|(i, p)| (p.id.as_str(), i)).collect();
	for r in rankings {
		let Around::Near { at, .. } = r.from else { continue };
		let (Some(n), Some((_, w))) = (nodes.iter().position(|o| *o == at), terms.iter().find(|(t, _)| *t == r.term)) else {
			continue;
		};
		for (rank, id) in r.ids.iter().enumerate().take(CAP) {
			if let Some(&i) = by_id.get(id.as_str()) {
				out[i][n] += w / total * (1. - rank as f64 / CAP as f64);
			}
		}
	}
	out
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The payload `_core`'s tests read: one whole Clermont study, frozen.
	fn clermont() -> (Model, payload::Trade) {
		let mut p: Payload = serde_json::from_str(include_str!("../../gmaps_scan_core/tests/it/clermont_payload.json")).unwrap();
		let trade = p.trade.take().expect("the Clermont fixture is a trade over a location");
		(Model::try_new(p).unwrap(), trade)
	}

	#[test]
	fn pressure_is_what_the_frozen_study_carries() {
		let (grid, t) = clermont();
		let computed = pressure(&grid, &t.pois, &t.tiers, t.lambda_m);
		assert_eq!(computed.len(), t.pressure.len());
		let worst = computed.iter().zip(&t.pressure).map(|(a, b)| (a - b).abs()).fold(0., f64::max);
		assert!(worst < 1e-12, "a cell's pressure is {worst:e} off what the fixture carries");
	}

	/// Dropping a tier lowers pressure, a wider catchment and a heavier tier raise it, and it is a
	/// function of its inputs alone.
	#[test]
	fn pressure_moves_with_what_is_on_the_ground() {
		let (grid, t) = clermont();
		let sum = |pois: &[PoiOut], tiers: &[TierOut], lambda_m: f64| pressure(&grid, pois, tiers, lambda_m).iter().sum::<f64>();
		let no_wash: Vec<PoiOut> = t.pois.iter().filter(|p| p.poi.tier != "wash").cloned().collect();
		let mut heavy = t.tiers.clone();
		heavy[0].weight *= 2.;

		let base = sum(&t.pois, &t.tiers, t.lambda_m);
		let (no_wash, wide, heavy) = (sum(&no_wash, &t.tiers, t.lambda_m), sum(&t.pois, &t.tiers, 4000.), sum(&t.pois, &heavy, t.lambda_m));
		assert!(no_wash < base, "dropping washes must lower pressure");
		assert!(wide > base, "wider λ must raise pressure");
		assert!(heavy > base, "a heavier tier must raise pressure");
		assert_eq!(base, sum(&t.pois, &t.tiers, t.lambda_m), "it is deterministic");
		insta::assert_snapshot!(format!("base {base:.6}\nno wash {no_wash:.6}\nlambda 4000 {wide:.6}\nfirst tier doubled {heavy:.6}"), @"
		base 27340.837444
		no wash 12574.450215
		lambda 4000 87845.339268
		first tier doubled 39915.287659
		");
	}
}
