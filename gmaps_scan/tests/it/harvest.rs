//! A fit reads every ordering held, each off what it is held under: what no study asks today, and every
//! version a newer one superseded, included.
use std::time::{Duration, UNIX_EPOCH};

use gmaps_scan::{harvest, testing};
use gmaps_scan_core::{Around, Ask, Fields, Listing, Node, grid::Bbox, pack::PackAt, scan::Device};
use gmaps_scan_rank::Corpus;
use gmaps_scan_sources::Region;
use serde_json::Value;

use crate::{Answers, described, listed, named, place};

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

	let maps = |id: &str, reviews: u32| {
		let mut p = place(id, id, reviews);
		p["kind"] = serde_json::json!({"category": {"id": null, "label": "Plombier"}});
		p
	};
	held.answer(
		&Ask::Pack(PackAt {
			term: "plombier".into(),
			at: [45.781, 3.071],
			zoom: 15,
			device: Device::Mobile,
			language: "fr".into(),
			depth: 20,
		}),
		serde_json::json!({"places": [maps("c", 7), maps("a", 31)]}),
		UNIX_EPOCH + Duration::from_secs(1_800_000_007),
	);

	let e = harvest(&held).unwrap();
	let mut got: Vec<(Region, &str, bool, Vec<&str>)> = e
		.observed
		.iter()
		.map(|o| (o.ranking.from, o.ranking.term.as_str(), o.by_maps, o.ranking.ids.iter().map(String::as_str).collect()))
		.collect();
	got.sort_by(|a, b| a.3.cmp(&b.3));
	assert_eq!(
		got,
		[
			(Region::Tile(TILE), "chauffagiste", false, vec!["a", "b", "c"]),
			(Region::Point([45.78, 3.07]), "plombier", false, vec!["a", "c"]),
			(Region::Tile(TILE), "chauffagiste", false, vec!["b", "a"]),
			(Region::Point([45.781, 3.071]), "plombier", true, vec!["c", "a"]),
			(Region::Point([45.76, 4.83]), "plombier", false, vec!["e", "f"]),
		],
		"each version of a listing, and a pack; a listing of nothing, nothing"
	);

	let corpus = Corpus::try_new(e).unwrap();
	let reviews: Vec<(&str, Vec<u32>)> = corpus
		.orderings()
		.iter()
		.filter(|o| o.term == "chauffagiste")
		.map(|o| (o.biz[0].id.as_str(), o.biz.iter().filter(|b| b.id == "a").map(|b| b.reviews).collect()))
		.collect();
	assert_eq!(reviews, [("a", vec![3]), ("b", vec![30])], "each ordering reads a place as it was then");
}
