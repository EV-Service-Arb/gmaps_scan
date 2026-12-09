//! A fit reads every ordering held, each off what it is held under: what no study asks today, and every
//! version a newer one superseded, included.
use std::time::{Duration, UNIX_EPOCH};

use gmaps_scan::{harvest, testing};
use gmaps_scan_core::{Area, Around, Ask, Country, Fields, LatLng, Listing, Node, Sampling, grid::Bbox};
use serde_json::Value;

use crate::{Answers, Dir, described, listed, named};

const TILE: Bbox = Bbox {
	lat: [45.775, 45.785],
	lon: [3.065, 3.075],
};

fn listing(term: &str, around: Around) -> Listing {
	Listing {
		term: term.into(),
		around,
		language: "fr".into(),
	}
}

#[test]
fn every_held_ordering_is_read_off_its_key() {
	let dir = Dir::new("harvest");
	testing::fixture(&dir.0).unwrap();
	let held = Answers::default();
	let node = Node {
		at: [testing::CENTER.lat, testing::CENTER.lng],
		tile: TILE,
		step_m: 600.,
		raw_m: 600.,
	};
	let keep = |listing: Listing, answer: Value, s: u64| {
		let ask = Ask::Listing {
			listing,
			depth: 60,
			fields: Fields::Described,
			node: Some(node),
		};
		held.answer(&ask, answer, UNIX_EPOCH + Duration::from_secs(1_800_000_000 + s));
	};
	keep(
		listing("chauffagiste", Around::Tile(TILE)),
		listed(
			vec![described("a", "Plomberie a", 3), described("b", "Plomberie b", 5), described("c", "Plomberie c", 7)],
			60,
			false,
		),
		0,
	);
	keep(
		listing("chauffagiste", Around::Tile(TILE)),
		listed(vec![described("b", "Plomberie b", 5), described("a", "Plomberie a", 30)], 60, false),
		2,
	);
	let near = Around::Near { at: [45.78, 3.07], radius_m: 300. };
	keep(listing("plombier", near), listed(vec![named("a"), named("c")], 20, false), 4);
	keep(listing("sanitaire", Around::Tile(TILE)), listed(Vec::new(), 60, false), 5);
	let lyon = Around::Near { at: [45.76, 4.83], radius_m: 300. };
	keep(listing("plombier", lyon), listed(vec![described("e", "e", 1), described("f", "f", 1)], 20, false), 6);

	let area = Area::Point {
		slug: "point".into(),
		country: Country::FR,
		center: LatLng { lat: 45.78, lng: 3.07 },
		radius_m: testing::RADIUS_M,
		sampling: Sampling::Lattice,
	};
	let work = gmaps_scan::Work::at(&dir.0, Box::new(held.clone()));
	let e = harvest(&[area], &work).unwrap();
	assert_eq!(e.len(), 1, "one area holds them");
	let mut got: Vec<(Around, &str, Vec<&str>)> = e[0].rankings.iter().map(|r| (r.from, r.term.as_str(), r.ids.iter().map(String::as_str).collect())).collect();
	got.sort_by(|a, b| a.2.cmp(&b.2));
	assert_eq!(
		got,
		[
			(Around::Tile(TILE), "chauffagiste", vec!["a", "b", "c"]),
			(near, "plombier", vec!["a", "c"]),
			(Around::Tile(TILE), "chauffagiste", vec!["b", "a"]),
		],
		"each version of a listing; a listing of nothing, nothing; and an ordering asked outside every area is not this one's"
	);
	let a = e[0].shops.iter().find(|s| s.id == "a").expect("a is described");
	assert_eq!(a.n_rev, 30., "a place is as its freshest description says");
	assert!(!e[0].places.is_empty(), "the area's labels are its grid's");
}
