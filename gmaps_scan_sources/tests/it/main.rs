mod acs_fixture;
mod geostat_fixture;
mod sweep;
mod tiers;

use std::{cell::RefCell, collections::HashMap, rc::Rc, time::SystemTime};

use gmaps_scan_core::{Ask, Key, Node, Reach, grid::Bbox};
use gmaps_scan_sources::{Answered, Held};

/// The sweep as Places reads it whole: 60 places a listing, the lattice's own step.
const WHOLE: Reach = Reach { depth: 60, precision: 0, cut: 0 };

/// Answers a test hands in as the host would have bought them, fetched now.
#[derive(Clone, Default)]
struct Answers(Rc<RefCell<HashMap<String, (serde_json::Value, Node)>>>);
impl Answers {
	fn answer(&self, ask: &Ask, answer: serde_json::Value) {
		self.0.borrow_mut().insert(ask.key().to_string(), (answer, ask.node().expect("the sweep asks from a node")));
	}
}
impl Held for Answers {
	fn held(&self, key: &Key) -> eyre::Result<Option<(serde_json::Value, SystemTime)>> {
		Ok(self.0.borrow().get(&key.to_string()).map(|(a, _)| (a.clone(), SystemTime::now())))
	}

	fn every(&self) -> eyre::Result<Vec<Answered>> {
		unreachable!("the sources' tests read what a study asks, never every answer")
	}

	fn nodes(&self, within: Bbox) -> eyre::Result<Vec<Node>> {
		let inside = |n: &Node| (within.lat[0]..=within.lat[1]).contains(&n.at[0]) && (within.lon[0]..=within.lon[1]).contains(&n.at[1]);
		let mut out: Vec<Node> = Vec::new();
		for n in self.0.borrow().values().map(|(_, n)| *n).filter(inside) {
			if !out.contains(&n) {
				out.push(n);
			}
		}
		Ok(out)
	}
}

/// A listing's answer of these described places, read to 60.
fn listed(places: &[serde_json::Value], more: bool) -> serde_json::Value {
	serde_json::json!({"places": places.iter().map(|p| serde_json::json!({"place": p})).collect::<Vec<_>>(), "depth": 60, "more": more})
}

/// A place described, at `at`, of `kind` (`gmaps_scan_core::Kind`'s form) where it has one.
fn place(id: &str, name: &str, at: [f64; 2], kind: serde_json::Value) -> serde_json::Value {
	serde_json::json!({
		"id": id, "name": name, "at": at, "address": null, "rating": null, "reviews": 0,
		"website": null, "phone": null, "status": null, "kind": kind,
	})
}

/// The term a listing is of.
fn term(a: &Ask) -> &str {
	let Ask::Listing { listing, .. } = a else { panic!("the sweep asks listings: {a:?}") };
	&listing.term
}
