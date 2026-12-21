mod clermont;
mod harvest;
mod lattice;
mod postal;
mod pull;
mod scan;

use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc, time::SystemTime};

use gmaps_scan::{Answered, Held};
use gmaps_scan_core::{Ask, Category, Country, Demand, Excluded, Gcid, Key, Keyword, Node, grid::Bbox};

/// An answer, when it was fetched, and the node it was asked from.
type Kept = (serde_json::Value, SystemTime, Option<Node>);
/// The latest version of each answer, by its key's text.
type Latest = HashMap<String, Kept>;

/// Answers a test hands in as its host would have bought them, each as of when it was fetched, and
/// every one a later answer to its body superseded.
#[derive(Clone, Default)]
struct Answers(Rc<RefCell<(Latest, Vec<Answered>)>>);
impl Answers {
	fn answer(&self, ask: &Ask, answer: serde_json::Value, at: SystemTime) {
		let (latest, older) = &mut *self.0.borrow_mut();
		if let Some((was, at, _)) = latest.insert(ask.key().to_string(), (answer, at, ask.node())) {
			older.push(Answered { key: ask.key(), answer: was, at });
		}
	}
}
impl Held for Answers {
	fn held(&self, key: &Key) -> eyre::Result<Option<(serde_json::Value, SystemTime)>> {
		Ok(self.0.borrow().0.get(&key.to_string()).map(|(a, at, _)| (a.clone(), *at)))
	}

	fn every(&self) -> eyre::Result<Vec<Answered>> {
		let (latest, older) = &*self.0.borrow();
		Ok(latest
			.iter()
			.map(|(key, (answer, at, _))| Answered {
				key: key.parse().expect("kept by its text"),
				answer: answer.clone(),
				at: *at,
			})
			.chain(older.iter().cloned())
			.collect())
	}

	fn nodes(&self, within: Bbox) -> eyre::Result<Vec<Node>> {
		let inside = |n: &Node| (within.lat[0]..=within.lat[1]).contains(&n.at[0]) && (within.lon[0]..=within.lon[1]).contains(&n.at[1]);
		let mut out: Vec<Node> = Vec::new();
		for n in self.0.borrow().0.values().filter_map(|(.., n)| *n).filter(inside) {
			if !out.contains(&n) {
				out.push(n);
			}
		}
		Ok(out)
	}
}

/// A work dir of its own, gone with the test.
struct Dir(PathBuf);
impl Dir {
	fn new(name: &str) -> Self {
		let p = std::env::temp_dir().join(format!("gmaps_scan_test_{name}_{}", std::process::id()));
		if p.exists() {
			std::fs::remove_dir_all(&p).unwrap(); // a killed run's
		}
		std::fs::create_dir_all(&p).unwrap();
		Self(p)
	}
}
impl Drop for Dir {
	fn drop(&mut self) {
		std::fs::remove_dir_all(&self.0).unwrap();
	}
}

/// One keyword at weight 1, and a demand that is the head count.
fn plumber() -> Category {
	Category {
		trade: Gcid {
			id: "gcid:plumber".into(),
			name: "Plombier".into(),
		},
		country: Country::FR,
		additional: Vec::new(),
		keywords: vec![Keyword {
			text: "plombier".into(),
			weight: Some(1.),
		}],
		excluded: Excluded::default(),
		demand: Some(Demand {
			expr: "ind".into(),
			columns: Vec::new(),
			layers: Vec::new(),
		}),
	}
}

/// A listing's answer naming these, read to `depth`.
fn listed(places: Vec<serde_json::Value>, depth: u8, more: bool) -> serde_json::Value {
	serde_json::json!({"places": places, "depth": depth, "more": more})
}

/// A listing's entry describing a place at the fixture's centre, as `gmaps_scan_core::Place` is.
fn described(id: &str, name: &str, reviews: u32) -> serde_json::Value {
	serde_json::json!({"place": place(id, name, reviews)})
}

/// A listing's entry naming a place by its id alone.
fn named(id: &str) -> serde_json::Value {
	serde_json::json!({ "id": id })
}

/// A place at the fixture's centre, as `gmaps_scan_core::Place` is.
fn place(id: &str, name: &str, reviews: u32) -> serde_json::Value {
	serde_json::json!({
		"id": id, "name": name, "at": [gmaps_scan::testing::CENTER.lat, gmaps_scan::testing::CENTER.lng],
		"address": null, "rating": 4.5, "reviews": reviews, "website": null, "phone": null, "status": null, "kind": null,
	})
}

/// The tile a sweep listing is about.
fn tile(a: &Ask) -> Bbox {
	match a {
		Ask::Listing { listing, .. } => match listing.around {
			gmaps_scan_core::Around::Tile(t) => t,
			gmaps_scan_core::Around::Near { .. } => panic!("a sweep lists a tile: {a:?}"),
		},
		_ => panic!("a sweep asks listings: {a:?}"),
	}
}
