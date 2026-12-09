//! What the browser is handed: the study, already evaluated.
//!
//! The shape lives here rather than beside the CLI because the map reads it back, and the map is
//! wasm — it may not link a single line of I/O.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{MAX_PRECISION, Reach, grid::Bbox};

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct Payload {
	pub name: String,
	/// [lat, lon] of the frame's circle, and its radius.
	pub center: [f64; 2],
	pub radius_m: f64,
	pub zoom: u8,
	/// 8 numbers per cell: (lon, lat) SW, SE, NE, NW.
	pub ring: Vec<f64>,
	pub place: Vec<String>,
	pub imputed: Vec<u8>,
	pub layers: Vec<LayerOut>,
	pub sampling: SamplingOut,
	/// Absent when a location was opened without one. Everything above is the location's, comes out
	/// of the statistical archive, and costs nothing to ask for.
	pub trade: Option<Trade>,
	/// Why the map is less than what was asked for — a refusal of whoever answers, or searches the
	/// work dir does not hold and this build would not buy.
	#[serde(default)]
	pub notice: Option<Notice>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct Notice {
	pub text: String,
	/// Searches of the lattice nothing is held over: neither theirs nor one over their tile. Set when that is
	/// the reason.
	pub missing: Option<usize>,
}

/// The half of a payload a category decides, and the whole of the half that is billed. One `Option`
/// rather than eight, because a demand surface with no competitors under it is not a state this
/// tool has anything to say about.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct Trade {
	/// Catchment decay, metres: [`crate::rank::LAMBDA_M`].
	pub lambda_m: f64,
	/// Competitor pressure, one per cell, over every competitor and every search at the tiers' own
	/// weights: the library's, computed at build.
	pub pressure: Vec<f64>,
	/// None: the category says nothing about demand, and nothing that reads it is offered.
	pub demand: Option<Demand>,
	pub tiers: Vec<TierOut>,
	/// The category's scored keywords, each weighed against its trade's name at 1. `w` is already
	/// scored against them; the what-if needs them because the business it scores does not exist yet.
	pub terms: Vec<TermOut>,
	/// The category's keywords it searches on and does not score.
	pub unweighted: Vec<String>,
	/// The inventory sweep's queries, most competitors on this map first.
	pub queries: Vec<QueryOut>,
	pub pois: Vec<PoiOut>,
	/// Listings the inventory sweep was answered with — what re-asking it buys again.
	pub searches: usize,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct Demand {
	/// The expression itself — the map has no other honest caption for it.
	pub note: String,
	pub values: Vec<f64>,
}

#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct TermOut {
	pub text: String,
	pub weight: f64,
}

#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct QueryOut {
	pub text: String,
	/// Distinct competitors on the map it returned, over every tile. The queries overlap by design.
	pub hits: usize,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct LayerOut {
	pub name: String,
	pub note: String,
	pub scale: Scale,
	pub values: Vec<f64>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct TierOut {
	pub name: String,
	pub weight: f64,
}

/// How a category files what a study's sweep holds, before anything is built of it: a host previews
/// a category with it, and nothing of it is kept.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct Filing {
	pub tiers: Vec<TierOut>,
	/// Each under its [`Poi::tier`], most reviewed first.
	pub competitors: Vec<Poi>,
	/// What Excluded dropped, each under the tier its search would have given it.
	pub excluded: Vec<Poi>,
	/// What a pull at the reach it was asked at buys.
	pub lacking: crate::Searches,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct PoiOut {
	#[serde(flatten)]
	pub poi: Poi,
	/// How much this one counts, from `rank`, normalised so the median of its tier is 1.
	pub w: f64,
	/// What the probe saw of this business from each of `SamplingOut::nodes`, and nothing modelled: a
	/// competitor's real reach is lumpy and one radial decay cannot say so. Empty until one of those
	/// nodes was probed, which is what decides whether the map offers an observed coverage layer.
	pub seen: Vec<f64>,
}

/// Whoever is already selling the service. The inventory that produces one is `gmaps_scan_sources`.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct Poi {
	pub id: String,
	pub name: String,
	pub addr: String,
	pub lat: f64,
	pub lng: f64,
	pub rating: Option<f64>,
	pub n_rev: f64,
	pub kind: Option<crate::Kind>,
	pub web: String,
	pub tel: String,
	pub tier: String,
	/// Unix seconds the freshest answer naming it was written. Provenance, like `imputed`: nothing is
	/// evicted, so without it a map drawn from two-year-old competitors looks like one drawn this morning.
	pub fetched_s: u64,
}

impl Poi {
	/// What a map's category list files it under ([`crate::model::Category::kind`]): its kind's id, else its
	/// label; empty for a place described as nothing.
	pub fn category(&self) -> &str {
		self.kind.as_ref().map_or("", |k| k.id().or(k.label()).expect("a kind is named by its id or its label"))
	}
}

/// Where a study's searches are asked from: the tiles of its lattice, at every precision.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct SamplingOut {
	pub step_m: f64,
	/// The `locationBias` radius a node is asked with: its tile's area, as a circle.
	pub bias_m: f64,
	/// Each level's tiles, from -[`MAX_PRECISION`] up; a ring's under 0 are none.
	pub levels: Vec<Vec<NodeOut>>,
}
impl SamplingOut {
	/// Level `p`'s tiles: 0's are the lattice's own, which the probe stands on and [`PoiOut::seen`] is by.
	pub fn level(&self, p: i8) -> &[NodeOut] {
		&self.levels[usize::try_from(p + MAX_PRECISION).expect("a level is within the precisions")]
	}

	/// The tiles at `reach`'s precision its cut keeps.
	pub fn kept(&self, reach: Reach) -> Vec<&NodeOut> {
		let at = self.level(reach.precision);
		match at.iter().map(|n| n.demand).collect::<Option<Vec<f64>>>() {
			Some(d) => at.iter().zip(reach.kept(&d)).filter(|(_, k)| *k).map(|(n, _)| n).collect(),
			None => at.iter().collect(),
		}
	}

	/// What a pull at `reach` starts from: the tiles of level min(p, 0) covering one it keeps.
	pub fn roots(&self, reach: Reach) -> Vec<&NodeOut> {
		let kept = self.kept(reach);
		self.level(reach.precision.min(0)).iter().filter(|r| kept.iter().any(|k| r.tile.covers(&k.tile))).collect()
	}
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct NodeOut {
	/// [lat, lon].
	pub at: [f64; 2],
	/// The square the sweep restricts to.
	pub tile: Bbox,
	/// The category's demand over the cells whose centre is in it; absent without one.
	pub demand: Option<f64>,
	/// Of what a pull starting from it asks, what is held; absent without a category, and above level
	/// 0, where no pull starts.
	pub held: Option<HeldOut>,
}

/// Of the searches a study asks from one node — the sweep's first pages — what is
/// held. The page reads full, partial or no reuse off it against its own age.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct HeldOut {
	pub asks: usize,
	pub held: usize,
	/// Unix seconds the oldest held one was fetched.
	pub oldest_s: Option<u64>,
}

#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scale {
	/// Rank, not magnitude — these quantities are heavy-tailed and a linear ramp shows one hot pixel.
	Percentile,
	Linear,
}
