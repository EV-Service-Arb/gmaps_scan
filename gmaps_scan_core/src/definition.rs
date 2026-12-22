//! A study as its host defines it: an area and a category, addressed by the SHA-256 of their
//! canonical form; and the searches a study lacks, which its host buys for a pull.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ask::{DEPTH_STEP, MAX_DEPTH};
pub use crate::payload::Scale;

/// Of a category's additional Google categories, each a tier after its trade's.
pub const MAX_ADDITIONAL: usize = 9;

/// Of a category's keywords.
pub const MAX_KEYWORDS: usize = 50;

/// Of an area's radius.
pub const MAX_RADIUS_M: f64 = 50_000.;

/// Of [`Reach::precision`], either way.
pub const MAX_PRECISION: i8 = 2;

/// How far a pull goes: how many places down each sweep listing is read, its lattice's step
/// × 2^-precision, and which tiles at that step it leaves out for their demand. A pull's, never a
/// definition's: the same study is pulled at any reach.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reach {
	/// In [`DEPTH_STEP`]s; whoever answers refuses one it cannot read when quoted. Past what a tile's
	/// listing holds, only a finer precision finds more.
	#[schemars(range(min = 20, max = 100))]
	pub depth: u8,
	/// Dyadic, so the lattices nest; 0 is the lattice's own step.
	#[schemars(range(min = -2, max = 2))]
	#[serde(default)]
	pub precision: i8,
	/// Percent: a tile whose demand is under this share of the mean of the others' is not asked. 0
	/// asks every one, as does a category with no demand.
	#[schemars(range(max = 100))]
	pub cut: u8,
}
impl Reach {
	pub fn check(&self) -> Result<(), Invalid> {
		match depth(self.depth) && (-MAX_PRECISION..=MAX_PRECISION).contains(&self.precision) && self.cut <= 100 {
			true => Ok(()),
			false => Err(Invalid(format!(
				"{self:?} is not a depth of {DEPTH_STEP} to {MAX_DEPTH} by {DEPTH_STEP} at a precision of ±{MAX_PRECISION}, cutting at most 100 %"
			))),
		}
	}

	/// Of the tiles at the precision, each by its demand: those a pull asks. Dropping one raises the
	/// others' mean, so the rest are read again until none is under the cut.
	pub fn kept(&self, demand: &[f64]) -> Vec<bool> {
		let share = f64::from(self.cut) / 100.;
		let mut kept = vec![true; demand.len()];
		loop {
			let (n, sum) = kept.iter().zip(demand).filter(|(k, _)| **k).fold((0_usize, 0.), |(n, s), (_, d)| (n + 1, s + d));
			if n < 2 {
				return kept;
			}
			let under: Vec<usize> = (0..demand.len()).filter(|&i| kept[i] && demand[i] < share * (sum - demand[i]) / (n - 1) as f64).collect();
			if under.is_empty() {
				assert!(kept.contains(&true), "the most demanded tile is at least the others' mean");
				return kept;
			}
			for i in under {
				kept[i] = false;
			}
		}
	}
}

/// The asks a pull at a [`Reach`] buys, each a listing to its depth.
#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Searches {
	/// This round's, which are certain: whether a page or a quadrant is behind one is known once it is answered.
	pub first: usize,
	/// What is held as it was answered, and each root nothing is held of at the mean of those that are;
	/// none when no root is.
	pub expected: Option<f64>,
	/// Every tile to the precision, each to the depth.
	pub at_most: usize,
}

/// Where a search is asked from: a node of a sampling lattice.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
	/// [lat, lon].
	pub at: [f64; 2],
	/// The square the sweep restricts to.
	pub tile: crate::grid::Bbox,
	pub step_m: f64,
	/// The step before it was rounded to 100 m.
	pub raw_m: f64,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
	pub area: Area,
	/// None is the area on its own: the grid's layers, and not one billed call.
	pub category: Option<Category>,
}
impl Definition {
	/// Fails on the first field that is not one a study can be asked with.
	pub fn check(&self) -> Result<(), Invalid> {
		let ensure = |ok: bool, why: String| if ok { Ok(()) } else { Err(Invalid(why)) };
		let a = &self.area;
		let slug = a.slug();
		ensure(
			!slug.is_empty() && slug.len() <= 64 && slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
			format!("area slug {slug:?} is not [a-z0-9-]{{1,64}}"),
		)?;
		let radius = |m: f64| {
			ensure(
				m.is_finite() && m > 0. && m <= MAX_RADIUS_M,
				format!("a radius of {m} m is not a distance up to {MAX_RADIUS_M} m"),
			)
		};
		match a {
			Area::City { place, cover, .. } => {
				ensure(
					!place.is_empty() && place.bytes().all(|b| b.is_ascii_alphanumeric()),
					format!("place {place:?} is not a code of the grid's place column"),
				)?;
				if let Cover::Radius(m) = cover {
					radius(*m)?;
				}
			}
			Area::Point { center, radius_m, .. } => {
				center.check()?;
				radius(*radius_m)?;
			}
		}
		let Some(c) = &self.category else { return Ok(()) };
		ensure(
			c.country == a.country().to_string(),
			format!("category {}·{} applied to an area in {}", c.trade.name, c.country, a.country()),
		)?;
		c.check()
	}

	/// What a study is regardless of how its host ordered a set.
	pub fn canonical(mut self) -> Self {
		self.category = self.category.map(Category::canonical);
		self
	}

	/// SHA-256 of the canonical form, hex: the study's address, since one slug or one category can
	/// be redefined under the same name.
	pub fn id(&self) -> String {
		sha256(&self.clone().canonical())
	}

	/// `<trade>·<CC>·<slug>`; the slug alone without a category.
	pub fn name(&self) -> String {
		match &self.category {
			Some(c) => format!("{}·{}·{}", c.trade.name, c.country, self.area.slug()),
			None => self.area.slug().to_owned(),
		}
	}
}

/// Keywords in [`keywords`]' form, each weight positive and finite.
pub fn weighed(k: &[Keyword]) -> Result<(), Invalid> {
	let texts: Vec<String> = k.iter().map(|k| k.text.clone()).collect();
	ensure(keywords(&texts)? == texts, "keywords are not as a category stores them".to_owned())?;
	for k in k {
		if let Some(w) = k.weight {
			ensure(weight(w), format!("the keyword {:?} weighs {w}", k.text))?;
		}
	}
	Ok(())
}

/// The trade's name as a keyword: the term every other is weighed against.
pub fn trade_keyword(trade: &Gcid) -> Result<String, Invalid> {
	Ok(keywords(std::slice::from_ref(&trade.name))?.remove(0))
}

/// Where a study stands. Its searches are asked from the nodes of a sampling lattice
/// (docs/ARCHITECTURE.md, Held, and a pull).
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Area {
	/// A commune, by the code the grid's place column names it with. Its lattice is the city's alone,
	/// whatever covers it, so every study of it shares what any of them bought.
	City { slug: String, country: Country, place: String, cover: Cover },
	/// A circle named by hand, on a lattice of its own that nothing else shares.
	Point {
		slug: String,
		country: Country,
		center: LatLng,
		radius_m: f64,
		sampling: Sampling,
	},
}
impl Area {
	pub fn slug(&self) -> &str {
		match self {
			Self::City { slug, .. } | Self::Point { slug, .. } => slug,
		}
	}

	pub fn country(&self) -> Country {
		match self {
			Self::City { country, .. } | Self::Point { country, .. } => *country,
		}
	}
}

/// The circle a city study frames.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Cover {
	/// About the town hall: the smallest radius holding 80 % of its people.
	Core,
	/// About any centre: the smallest circle holding 90 % of its people.
	Hull,
	/// Metres about the town hall.
	Radius(f64),
}

impl std::fmt::Display for Cover {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::Core => f.write_str("Core"),
			Self::Hull => f.write_str("Hull"),
			Self::Radius(m) if *m < 1000. => write!(f, "{m:.0} m"),
			Self::Radius(m) => write!(f, "{} km", (m / 100.).round() / 10.),
		}
	}
}

/// How a point's nodes are laid out.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Sampling {
	/// A square lattice anchored on the centre.
	Lattice,
	/// A node on the centre, and 6k on the ring k steps out (docs/rings.typ).
	Rings,
}

/// A trade set up for a country: everything a study of it reads, whichever area it is applied to.
/// Its competitors are tiered by which of its Google categories' searches found them, first match
/// wins (docs/ARCHITECTURE.md, Placement).
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Category {
	/// Tier 1, what its searches return, and the weight of 1 the rest is weighed against: searched by
	/// its name and by each keyword. Its name is what a study is called by.
	pub trade: Gcid,
	/// ISO 3166-1 alpha-2, where Google lists `trade`: any country, though only a [`Country`]'s is studied.
	pub country: String,
	/// A tier each after the trade's, in this order: what the search of its exact name returns.
	pub additional: Vec<Additional>,
	/// [`keywords`]' form, the trade's name among them at weight 1.
	pub keywords: Vec<Keyword>,
	pub excluded: Excluded,
	/// None: no demand surface, and nothing that reads one.
	pub demand: Option<Demand>,
}
impl Category {
	/// Keywords are a set; the additional categories' order is not, as first match wins.
	fn canonical(mut self) -> Self {
		self.keywords.sort_by(|a, b| a.text.cmp(&b.text));
		self
	}

	/// SHA-256 of the canonical form, hex: one setting of a trade, told apart from its others.
	pub fn id(&self) -> String {
		sha256(&self.clone().canonical())
	}

	/// Fails on the first field a study of it could not be built from.
	pub fn check(&self) -> Result<(), Invalid> {
		let c = self;
		let named = format!("category {}·{}", c.trade.name, c.country);
		ensure(
			c.country.len() == 2 && c.country.bytes().all(|b| b.is_ascii_uppercase()),
			format!("{named}: {:?} is not an ISO 3166-1 alpha-2 code", c.country),
		)?;
		let googles: Vec<&Gcid> = std::iter::once(&c.trade).chain(c.additional.iter().map(|x| &x.google)).collect();
		ensure(
			c.additional.len() <= MAX_ADDITIONAL,
			format!("{named} carries {} additional Google categories, not ≤ {MAX_ADDITIONAL}", c.additional.len()),
		)?;
		for (i, g) in googles.iter().enumerate() {
			ensure(g.id.starts_with("gcid:") && g.id.len() > 5, format!("Google category {:?} is not a gcid", g.id))?;
			ensure(!g.name.trim().is_empty(), format!("Google category {} has no name", g.id))?;
			ensure(!googles[..i].iter().any(|o| o.id == g.id), format!("{named} carries {} twice", g.id))?;
		}
		for x in &c.additional {
			ensure(weight(x.weight), format!("{named}'s {} weighs {}", x.google.id, x.weight))?;
		}
		weighed(&c.keywords)?;
		let own = trade_keyword(&c.trade)?;
		ensure(
			c.keywords.iter().any(|k| k.text == own && k.weight == Some(1.)),
			format!("{named} does not carry its trade's name {own:?} as a keyword at weight 1"),
		)?;
		c.excluded.check()?;
		c.demand.as_ref().map_or(Ok(()), Demand::check)
	}
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Keyword {
	pub text: String,
	/// What ranking for it is worth against the trade's name; None: scanned, not scored.
	pub weight: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Additional {
	pub google: Gcid,
	/// A competitor of its tier against one of the trade's.
	pub weight: f64,
}

/// Places the sweep turns up that are never competitors, checked before any tier.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Excluded {
	/// Lowercase; a place whose name holds one.
	pub words: Vec<String>,
	/// Places types (`hardware_store`); a place a Places type describes, as one of them.
	pub types: Vec<String>,
	/// Business Profile categories (`gcid:hardware_store`); a place a category describes, as one of them.
	#[serde(default, skip_serializing_if = "Vec::is_empty")] // none is what a category kept before it had them, so its address holds
	pub categories: Vec<String>,
}
impl Excluded {
	pub fn check(&self) -> Result<(), Invalid> {
		for (i, w) in self.words.iter().enumerate() {
			ensure(!w.is_empty() && *w == w.trim().to_lowercase(), format!("the excluded word {w:?} is not trimmed lowercase"))?;
			ensure(!self.words[..i].contains(w), format!("the word {w:?} is excluded twice"))?;
		}
		for (i, t) in self.types.iter().enumerate() {
			ensure(
				!t.is_empty() && t.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
				format!("the excluded type {t:?} is not a Places type"),
			)?;
			ensure(!self.types[..i].contains(t), format!("the type {t:?} is excluded twice"))?;
		}
		for (i, c) in self.categories.iter().enumerate() {
			ensure(c.starts_with("gcid:") && c.len() > 5, format!("the excluded category {c:?} is not a gcid"))?;
			ensure(!self.categories[..i].contains(c), format!("the category {c:?} is excluded twice"))?;
		}
		Ok(())
	}
}

/// What the country's grid means to the trade, per cell.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Demand {
	/// Over the grid's columns and `columns`.
	pub expr: String,
	/// Derived before `expr` reads them, in order.
	pub columns: Vec<Column>,
	/// Heat layers the trade adds to the country's.
	pub layers: Vec<Layer>,
}
impl Demand {
	pub fn check(&self) -> Result<(), Invalid> {
		ensure(!self.expr.trim().is_empty(), "the demand is empty".to_owned())?;
		for (i, col) in self.columns.iter().enumerate() {
			let ident = col.name.bytes().next().is_some_and(|b| b.is_ascii_lowercase()) && col.name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
			ensure(ident, format!("the column {:?} is not [a-z][a-z0-9_]*", col.name))?;
			ensure(!col.expr.trim().is_empty(), format!("the column {} is empty", col.name))?;
			ensure(!self.columns[..i].iter().any(|o| o.name == col.name), format!("the column {} is derived twice", col.name))?;
		}
		for (i, l) in self.layers.iter().enumerate() {
			ensure(
				!l.name.trim().is_empty() && !l.expr.trim().is_empty(),
				format!("the layer {:?} has no name or no expression", l.name),
			)?;
			ensure(!self.layers[..i].iter().any(|o| o.name == l.name), format!("the layer {} is added twice", l.name))?;
		}
		Ok(())
	}
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
	pub name: String,
	pub expr: String,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
	pub name: String,
	pub expr: String,
	pub scale: Scale,
	pub note: String,
}

/// One of Google's Business Profile categories, named in the country's language.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Gcid {
	pub id: String,
	pub name: String,
}

/// ISO 3166-1 alpha-2, of the countries a base is compiled in for.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize, strum::Display, strum::EnumString, strum::VariantArray)]
#[schemars(rename = "BaseCountry")]
pub enum Country {
	FR,
	US,
}
impl Country {
	/// ISO 639-1: what a study there is asked in.
	pub fn language(self) -> &'static str {
		match self {
			Self::FR => "fr",
			Self::US => "en",
		}
	}
}

#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[schemars(rename = "Coordinates")]
pub struct LatLng {
	pub lat: f64,
	pub lng: f64,
}
impl LatLng {
	pub(crate) fn check(&self) -> Result<(), Invalid> {
		ensure((-90. ..=90.).contains(&self.lat) && (-180. ..=180.).contains(&self.lng), format!("{self:?} is not on the globe"))
	}
}

/// A definition its host could not have handed in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Invalid(pub String);
impl std::fmt::Display for Invalid {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(&self.0)
	}
}
impl std::error::Error for Invalid {}

/// A category's keywords as stored: each trimmed, its inner whitespace one space, lowercased, at
/// most 80 chars; at most 50, none twice. A keyword names no city: the grid point is the location,
/// and a city term is one location's own.
pub fn keywords(raw: &[String]) -> Result<Vec<String>, Invalid> {
	let mut out: Vec<String> = Vec::with_capacity(raw.len());
	for typed in raw {
		let k = typed.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
		ensure(!k.is_empty(), "a keyword is not empty".to_owned())?;
		ensure(k.chars().count() <= 80, format!("{k:?} is over 80 characters"))?;
		ensure(!out.contains(&k), format!("{typed:?} is the keyword {k:?} twice"))?;
		out.push(k);
	}
	ensure(out.len() <= MAX_KEYWORDS, format!("{} keywords: a category takes {MAX_KEYWORDS}", out.len()))?;
	Ok(out)
}

pub(crate) fn sha256(v: &impl Serialize) -> String {
	let bytes = serde_json::to_vec(v).expect("a definition serialises");
	Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// A listing's depth: [`DEPTH_STEP`] to [`MAX_DEPTH`] by [`DEPTH_STEP`].
pub(crate) fn depth(d: u8) -> bool {
	d.is_multiple_of(DEPTH_STEP) && (DEPTH_STEP..=MAX_DEPTH).contains(&d)
}

/// ISO 639-1.
pub(crate) fn language(l: &str) -> Result<(), Invalid> {
	ensure(l.len() == 2 && l.bytes().all(|b| b.is_ascii_lowercase()), format!("{l:?} is not a language's two-letter code"))
}

fn weight(w: f64) -> bool {
	w.is_finite() && w > 0.
}

pub(crate) fn ensure(ok: bool, why: String) -> Result<(), Invalid> {
	if ok { Ok(()) } else { Err(Invalid(why)) }
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A study's address is its definition's: one that moves is every work dir's studies keyed anew.
	#[test]
	fn a_study_keeps_its_address() {
		let def = Definition {
			area: Area::City {
				slug: "lyon".into(),
				country: Country::FR,
				place: "69123".into(),
				cover: Cover::Core,
			},
			category: Some(Category {
				trade: Gcid {
					id: "gcid:plumber".into(),
					name: "Plombier".into(),
				},
				country: "FR".into(),
				additional: vec![],
				keywords: vec![
					Keyword {
						text: "plombier".into(),
						weight: Some(1.),
					},
					Keyword {
						text: "fuite d'eau".into(),
						weight: None,
					},
				],
				excluded: Excluded::default(),
				demand: None,
			}),
		};
		def.check().unwrap();
		assert_eq!(def.id(), PINNED);
	}

	const PINNED: &str = "bcc89d269d0927f95dc35c34d0deb91260ee38e5f4aea03ff65e71951edb9b61";
}
