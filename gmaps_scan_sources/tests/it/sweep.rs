//! The sweep asks each term's listing of each node's tile, to the pull's depth, and takes what it lists as
//! all there is at that precision.
use gmaps_scan_core::{Category, Country, Excluded, Gcid, Keyword, Node, grid::Bbox};
use gmaps_scan_sources::{Frame, Work, poi};

use crate::{Answers, WHOLE, listed};

fn plumber() -> Category {
	Category {
		trade: Gcid {
			id: "gcid:plumber".into(),
			name: "plombier".into(),
		},
		country: Country::FR,
		additional: Vec::new(),
		keywords: vec![Keyword {
			text: "plombier".into(),
			weight: Some(1.),
		}],
		excluded: Excluded::default(),
		demand: None,
	}
}

/// A listing to the depth is all a tile is asked for at its precision, cut short or not.
#[test]
fn a_full_tile_is_asked_no_further() {
	let dir = std::env::temp_dir().join(format!("gmaps_scan_test_full_{}", std::process::id()));
	if dir.exists() {
		std::fs::remove_dir_all(&dir).unwrap(); // a killed run's
	}
	let held = Answers::default();
	let work = Work::at(&dir, Box::new(held.clone()));
	let nodes: Vec<Node> = [[45.76, 3.07], [45.78, 3.09]]
		.into_iter()
		.map(|at| Node {
			at,
			tile: Frame { center: at, radius_m: 700. }.bbox(),
			step_m: 1400.,
			raw_m: 1400.,
		})
		.collect();
	let tiles: Vec<Bbox> = nodes.iter().map(|n| n.tile).collect();
	let asks = poi::cached(&plumber(), nodes.to_vec().into(), &work).unwrap().asks(WHOLE, &tiles).unwrap();
	assert_eq!(asks.len(), nodes.len(), "one listing of each tile");
	for (t, a) in asks.iter().enumerate() {
		let places: Vec<_> = (0..60)
			.map(|i| crate::place(&format!("{t}-{i}"), "Plomberie", a.node().unwrap().at, serde_json::Value::Null))
			.collect();
		held.answer(a, listed(&places, true));
	}
	let inv = poi::cached(&plumber(), nodes.to_vec().into(), &work).unwrap();
	assert!(
		inv.asks(WHOLE, &tiles).unwrap().is_empty(),
		"{} more listings after one to the depth",
		inv.asks(WHOLE, &tiles).unwrap().len()
	);
	assert_eq!(inv.calls, asks.len());
	assert_eq!(inv.pois.len(), asks.len() * 60);
	assert!(inv.held.iter().all(|h| (h.asks, h.held) == (1, 1)), "each tile's one listing is held");
	if dir.exists() {
		std::fs::remove_dir_all(&dir).unwrap();
	}
}
