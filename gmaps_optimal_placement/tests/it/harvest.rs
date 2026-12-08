//! A fit reads every ordering held, each off its own request: what no study asks today, and every
//! version a newer one superseded, included.
use std::time::{Duration, UNIX_EPOCH};

use gmaps_optimal_placement::{Region, harvest, testing};
use gmaps_optimal_placement_core::{Area, Ask, Country, LatLng, Node, Sampling, grid::Bbox};
use serde_json::{Value, json};

use crate::{Answers, Dir};

const TILE: Bbox = Bbox {
	lat: [45.775, 45.785],
	lon: [3.065, 3.075],
};

fn shop(id: &str, reviews: u32) -> Value {
	json!({
		"id": id,
		"displayName": {"text": format!("Plomberie {id}")},
		"location": {"latitude": testing::CENTER.lat, "longitude": testing::CENTER.lng},
		"rating": 4.5,
		"userRatingCount": reviews,
	})
}

fn swept(q: &str, token: Option<&str>) -> Value {
	let mut body = json!({
		"textQuery": q,
		"pageSize": 20,
		"locationRestriction": {"rectangle": {
			"low": {"latitude": TILE.lat[0], "longitude": TILE.lon[0]},
			"high": {"latitude": TILE.lat[1], "longitude": TILE.lon[1]},
		}},
	});
	if let Some(t) = token {
		body["pageToken"] = t.into();
	}
	body
}

#[test]
fn every_held_ordering_is_read_off_its_request() {
	let dir = Dir::new("harvest");
	testing::fixture(&dir.0).unwrap();
	let held = Answers::default();
	let node = Node {
		at: [testing::CENTER.lat, testing::CENTER.lng],
		tile: TILE,
		step_m: 600.,
		raw_m: 600.,
	};
	let keep = |body: Value, answer: Value, s: u64| {
		let ask = Ask {
			mask: String::new(),
			body: body.to_string(),
			node,
		};
		held.answer(&ask, answer, UNIX_EPOCH + Duration::from_secs(1_800_000_000 + s));
	};
	keep(swept("chauffagiste", None), json!({"places": [shop("a", 3), shop("b", 5)], "nextPageToken": "T1"}), 0);
	keep(swept("chauffagiste", Some("T1")), json!({"places": [shop("c", 7)]}), 1);
	keep(swept("chauffagiste", None), json!({"places": [shop("b", 5), shop("a", 30)]}), 2);
	keep(swept("chauffagiste", Some("gone")), json!({"places": [shop("d", 1)]}), 3);
	let circle = json!({"textQuery": "plombier", "pageSize": 20, "locationBias": {"circle": {"center": {"latitude": 45.78, "longitude": 3.07}, "radius": 300.}}});
	keep(circle, json!({"places": [{"id": "a"}, {"id": "c"}]}), 4);
	keep(swept("sanitaire", None), json!({"places": []}), 5);
	let lyon = json!({"textQuery": "plombier", "pageSize": 20, "locationBias": {"circle": {"center": {"latitude": 45.76, "longitude": 4.83}, "radius": 300.}}});
	keep(lyon, json!({"places": [shop("e", 1), shop("f", 1)]}), 6);

	let area = Area::Point {
		slug: "point".into(),
		country: Country::FR,
		center: LatLng { lat: 45.78, lng: 3.07 },
		radius_m: testing::RADIUS_M,
		sampling: Sampling::Lattice,
		step_m: None,
	};
	let work = gmaps_optimal_placement::Work::at(&dir.0, Box::new(held.clone()));
	let e = harvest(&[area], &work).unwrap();
	assert_eq!(e.len(), 1, "one area holds them");
	let mut got: Vec<(Region, &str, Vec<&str>)> = e[0].rankings.iter().map(|r| (r.from, r.term.as_str(), r.ids.iter().map(String::as_str).collect())).collect();
	got.sort_by(|a, b| a.2.cmp(&b.2));
	assert_eq!(
		got,
		[
			(Region::Tile(TILE), "chauffagiste", vec!["a", "b", "c"]),
			(Region::Node([45.78, 3.07], 300.), "plombier", vec!["a", "c"]),
			(Region::Tile(TILE), "chauffagiste", vec!["b", "a"]),
		],
		"each version of a first page with the pages asked after it; a page whose first none holds, nothing, and an ordering asked outside every area is not this one's"
	);
	let a = e[0].shops.iter().find(|s| s.id == "a").expect("a is described");
	assert_eq!(a.n_rev, 30., "a place is as its freshest description says");
	assert!(!e[0].places.is_empty(), "the area's labels are its grid's");
}
