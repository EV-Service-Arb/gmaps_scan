//! A postal code's ground: the communes the commune list files under it, their outlines joined, and
//! the demand a study's cells put in them. France files a commune under one or more postal codes and
//! publishes no outline of a code, so a code is drawn as its communes are.
use std::collections::{BTreeMap, BTreeSet, HashMap};

use eyre::{Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A commune as the commune list draws it.
#[derive(Clone, Debug)]
pub struct Commune {
	pub code: String,
	pub name: String,
	pub postal_codes: Vec<String>,
	/// [lon, lat], each ring closed.
	pub rings: Vec<Vec<[f64; 2]>>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Postal {
	/// Every code a cell's commune is filed under, by code.
	pub areas: Vec<PostalArea>,
	/// Cells whose commune the list no longer holds (merged since the grid's vintage).
	pub unplaced: Unplaced,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct PostalArea {
	pub code: String,
	/// Every commune filed under it, the cells' or not.
	pub communes: Vec<Named>,
	/// The union of its communes, [lon, lat], each ring closed: outer rings counter-clockwise, holes clockwise.
	pub rings: Vec<Vec<[f64; 2]>>,
	/// The cells' demand in its communes, a commune's shared equally among its codes; none without a demand.
	pub demand: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Named {
	pub code: String,
	pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Unplaced {
	pub communes: Vec<String>,
	pub demand: Option<f64>,
}

/// `places` a cell's commune code each, `demand` its value each when the category has one.
pub fn postal(places: &[String], demand: Option<&[f64]>, communes: &[Commune]) -> Result<Postal> {
	if let Some(d) = demand {
		ensure!(d.len() == places.len(), "{} demand values for {} cells", d.len(), places.len());
	}
	let by_code: HashMap<&str, &Commune> = communes.iter().map(|c| (c.code.as_str(), c)).collect();
	let mut held: HashMap<&str, f64> = HashMap::new();
	let mut unplaced = (BTreeSet::new(), 0.);
	for (i, place) in places.iter().enumerate() {
		let v = demand.map_or(0., |d| d[i]);
		match by_code.get(place.as_str()) {
			Some(c) => *held.entry(c.code.as_str()).or_default() += v,
			None => {
				unplaced.0.insert(place.clone());
				unplaced.1 += v;
			}
		}
	}
	let mut filed: BTreeMap<&str, Vec<&Commune>> = BTreeMap::new();
	for c in communes {
		for p in &c.postal_codes {
			filed.entry(p.as_str()).or_default().push(c);
		}
	}
	let drawn: BTreeSet<&str> = held.keys().flat_map(|c| by_code[c].postal_codes.iter().map(String::as_str)).collect();
	let areas = drawn
		.into_iter()
		.map(|code| {
			let members = &filed[code];
			Ok(PostalArea {
				code: code.to_owned(),
				communes: members
					.iter()
					.map(|c| Named {
						code: c.code.clone(),
						name: c.name.clone(),
					})
					.collect(),
				rings: union(members.iter().flat_map(|c| &c.rings)).map_err(|e| e.wrap_err(format!("postal code {code}")))?,
				demand: demand.map(|_| members.iter().map(|c| held.get(c.code.as_str()).copied().unwrap_or(0.) / c.postal_codes.len() as f64).sum()), // a commune no cell is in holds none of the study's
			})
		})
		.collect::<Result<_>>()?;
	Ok(Postal {
		areas,
		unplaced: Unplaced {
			communes: unplaced.0.into_iter().collect(),
			demand: demand.map(|_| unplaced.1),
		},
	})
}

type Vertex = (u64, u64);

/// The outline of rings that tile without overlap and share their borders vertex for vertex, as the
/// commune list's do: an edge two rings share is inside, every other one is on the outline. A border
/// drawn twice with other vertices is not seen, and stays a line inside.
fn union<'a>(rings: impl Iterator<Item = &'a Vec<[f64; 2]>>) -> Result<Vec<Vec<[f64; 2]>>> {
	let key = |p: [f64; 2]| (p[0].to_bits(), p[1].to_bits());
	let mut edges: HashMap<(Vertex, Vertex), u8> = HashMap::new();
	for ring in rings {
		ensure!(ring.len() >= 4 && ring.first() == ring.last(), "a ring of {} points, not closed", ring.len());
		for w in ring.windows(2) {
			let (a, b) = (key(w[0]), key(w[1]));
			*edges.entry(if a < b { (a, b) } else { (b, a) }).or_default() += 1;
		}
	}
	let mut next: HashMap<Vertex, Vec<Vertex>> = HashMap::new();
	for (&(a, b), &n) in &edges {
		match n {
			1 => {
				next.entry(a).or_default().push(b);
				next.entry(b).or_default().push(a);
			}
			2 => {}
			_ => bail!("an edge {n} rings share: they overlap"),
		}
	}
	let mut starts: Vec<Vertex> = next.keys().copied().collect();
	starts.sort_unstable();
	let mut out = Vec::new();
	for start in starts {
		while !next[&start].is_empty() {
			let mut ring = vec![point(start)];
			let mut at = start;
			loop {
				let to = next.get_mut(&at).expect("an edge's ends are keys").pop().expect("closed rings leave every vertex an even degree");
				let back = next.get_mut(&to).expect("an edge's ends are keys");
				back.swap_remove(back.iter().position(|v| *v == at).expect("each edge is kept both ways"));
				ring.push(point(to));
				at = to;
				if at == start {
					break;
				}
			}
			out.push(ring);
		}
	}
	let depths: Vec<usize> = out
		.iter()
		.enumerate()
		.map(|(i, r)| {
			let probe = [(r[0][0] + r[1][0]) / 2., (r[0][1] + r[1][1]) / 2.];
			out.iter().enumerate().filter(|(j, o)| *j != i && inside(probe, o)).count()
		})
		.collect();
	for (ring, depth) in out.iter_mut().zip(depths) {
		if (area(ring) > 0.) != (depth % 2 == 0) {
			ring.reverse();
		}
	}
	Ok(out)
}

fn point(v: Vertex) -> [f64; 2] {
	[f64::from_bits(v.0), f64::from_bits(v.1)]
}

/// Twice the signed area: positive counter-clockwise.
fn area(ring: &[[f64; 2]]) -> f64 {
	ring.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum()
}

fn inside(p: [f64; 2], ring: &[[f64; 2]]) -> bool {
	ring.windows(2)
		.filter(|w| (w[0][1] > p[1]) != (w[1][1] > p[1]) && p[0] < w[0][0] + (p[1] - w[0][1]) / (w[1][1] - w[0][1]) * (w[1][0] - w[0][0]))
		.count()
		% 2 == 1
}
