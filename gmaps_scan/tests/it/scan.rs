//! A scan, as its host drives it: ask what it lacks since it began, buy it, ask again until nothing
//! is, then read it. Offline, over answers handed in as a host would have bought them.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gmaps_scan::{Region, Work, scan, testing};
use gmaps_scan_core::{
	Area, Ask, Country, Sampling,
	scan::{Answer, Device, Incomparable, MASK, Rank, Read, Setup, Shape, Source, Target, Verdict},
};
use serde_json::json;

use crate::{Answers, Dir};

fn setup(depth: u8) -> Setup {
	Setup {
		target: Some(Target {
			place_id: "me".into(),
			name: "Plomberie Moi".into(),
			at: testing::CENTER,
		}),
		terms: vec!["plombier".into(), "fuite d'eau".into()],
		shape: Shape::Square { side: 3 },
		spacing_m: 500,
		center: testing::CENTER,
		off: vec![8],
		depth,
		source: Source::Places,
	}
}

/// What a run buys next, without the cells they answer.
fn asks(s: &Setup, work: &Work) -> Vec<Ask> {
	scan::asks(s, work).unwrap().into_iter().map(|l| l.ask).collect()
}

fn work(dir: &Dir, held: &Answers, since: SystemTime) -> Work {
	Work::at(&dir.0, Box::new(held.clone())).since(Some(since))
}

fn ids(ids: &[&str]) -> serde_json::Value {
	json!({ "places": ids.iter().map(|id| json!({"id": id})).collect::<Vec<_>>() })
}

fn place(id: &str, name: &str) -> serde_json::Value {
	json!({"id": id, "displayName": {"text": name}, "location": {"latitude": testing::CENTER.lat, "longitude": testing::CENTER.lng}, "rating": 4.5, "userRatingCount": 12})
}

/// Every point asked but those off, each term from the point itself — ids only, biased about it — and
/// from no lattice node, so no study's lattice snaps to it.
#[test]
fn a_scan_asks_each_point_on_for_each_term_ids_only() {
	let (dir, held, s) = (Dir::new("scan_asks"), Answers::default(), setup(20));
	let lacking = scan::asks(&s, &work(&dir, &held, SystemTime::now())).unwrap();
	for l in &lacking {
		let (t, p) = l.cell.expect("a search answers a cell");
		let body: serde_json::Value = serde_json::from_str(l.ask.body()).unwrap();
		assert_eq!(body["textQuery"], s.terms[t].as_str());
		assert_eq!(body["locationBias"]["circle"]["center"]["latitude"], s.points()[p].at[0]);
	}
	let asks = asks(&s, &work(&dir, &held, SystemTime::now()));
	assert_eq!(asks.len(), 8 * 2, "{asks:?}");
	assert_eq!(s.searches().first, asks.len());
	let points = s.points();
	for a in &asks {
		assert_eq!(a.mask(), MASK);
		assert_eq!(a.node(), None);
		let body: serde_json::Value = serde_json::from_str(a.body()).unwrap();
		let c = &body["locationBias"]["circle"]["center"];
		let at = [c["latitude"].as_f64().unwrap(), c["longitude"].as_f64().unwrap()];
		assert_ne!(at, points[8].at, "a point off is never asked");
		assert!(points.iter().any(|p| p.at == at), "{at:?} is a point of the grid");
	}
}

/// A scan reads only what was answered since it began: what was bought before is asked again, and once
/// that is held nothing is lacking but the places' details.
#[test]
fn a_scan_asks_again_what_was_answered_before_it_began() {
	let (dir, held, s) = (Dir::new("scan_again"), Answers::default(), setup(20));
	let then = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
	for a in asks(&s, &work(&dir, &held, then)) {
		held.answer(&a, ids(&["rival"]), then);
	}
	let began = then + Duration::from_secs(60);
	let again = asks(&s, &work(&dir, &held, began));
	assert_eq!(again.iter().filter(|a| matches!(a, Ask::Search { .. })).count(), 16, "every search again");
	assert!(scan::read(&s, &work(&dir, &held, began)).unwrap().cells.iter().flatten().all(Option::is_none));
	for a in again.iter().filter(|a| matches!(a, Ask::Search { .. })) {
		held.answer(a, ids(&["rival", "me"]), began + Duration::from_secs(1));
	}
	let left = asks(&s, &work(&dir, &held, began));
	assert_eq!(left, [Ask::details("me"), Ask::details("rival")], "the details of what the answers name");
}

/// Past the first page, a page is asked only once the one before it says one is behind it, and a
/// search that ends short of the depth is whole.
#[test]
fn a_deeper_scan_pages_only_where_a_page_is_behind() {
	let (dir, held, s) = (Dir::new("scan_pages"), Answers::default(), Setup { terms: vec!["plombier".into()], ..setup(40) });
	let now = SystemTime::now();
	let first = asks(&s, &work(&dir, &held, now));
	assert_eq!(first.len(), 8);
	held.answer(&first[0], json!({"places": [{"id": "a"}], "nextPageToken": "T"}), now);
	for a in &first[1..] {
		held.answer(a, ids(&["a"]), now);
	}
	let behind = asks(&s, &work(&dir, &held, now));
	let searches: Vec<&Ask> = behind.iter().filter(|a| matches!(a, Ask::Search { .. })).collect();
	assert_eq!(searches.len(), 1, "{behind:?}");
	assert!(searches[0].body().contains(r#""pageToken":"T""#));
	held.answer(searches[0], ids(&["me"]), now);
	let read = scan::read(&s, &work(&dir, &held, now)).unwrap();
	assert_eq!(read.rank("me", 0, 0), Some(Rank::At(2)), "the second page's first is 21st… of what Places handed back: 2nd here");
	assert_eq!(read.rank("me", 0, 1), Some(Rank::Past));
}

/// ARP over the cells found, ATRP with a miss as depth + 1, SoLV the share in the top 3; a cell
/// unanswered is in no denominator.
#[test]
fn a_scan_figures_as_documented() {
	let s = Setup {
		terms: vec!["plombier".into()],
		..setup(20)
	};
	let mut cells = vec![vec![None; 9]];
	let answer = |ids: &[&str]| {
		Some(gmaps_scan_core::scan::Answer {
			ids: ids.iter().map(|s| (*s).to_owned()).collect(),
			fetched_s: 1_800_000_000,
		})
	};
	cells[0][0] = answer(&["x", "me"]);
	cells[0][1] = answer(&["x", "y", "me"]);
	cells[0][2] = answer(&["me", "x"]);
	cells[0][6] = answer(&["x"]);
	let read = Read {
		setup: s.clone(),
		cells,
		places: Vec::new(),
	};
	let f = read.figures("me", &[0], &read.asked());
	assert_eq!((f.found, f.answered), (3, 4));
	assert_eq!(f.arp, Some(2.));
	assert_eq!(f.atrp, Some((2. + 3. + 1. + 21.) / 4.));
	assert_eq!(f.solv, Some(75.));
	let rivals = read.rivals(&[0]);
	assert_eq!(rivals.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["x", "y"], "most SoLV first");
	let [nw, ne, sw, _] = read.quadrants("me", &[0], None);
	assert_eq!(nw.verdict, Some(Verdict::Held), "{nw:?}");
	assert_eq!(ne.figures.answered, 2, "the top row's middle is in both northern quadrants: {ne:?}");
	assert_eq!(sw.verdict, Some(Verdict::Weak), "weak, and no study says what presses there: {sw:?}");
	let pressed = read.quadrants("me", &[0], Some(&[10.; 9]));
	assert_eq!(pressed[2].verdict, Some(Verdict::CheapestGain), "{:?}", pressed[2]);

	let deeper = Read {
		setup: Setup { depth: 40, ..s.clone() },
		..read.clone()
	};
	assert_eq!(read.moved(&deeper, "me", "plombier"), Err(Incomparable::Depth));
	let moved = read.moved(&read, "me", "plombier").unwrap();
	assert_eq!(&moved[..4], [Some(0), Some(0), Some(0), None]);
}

/// A scan's answers are harvested as orderings from a searcher at each point, so they train the model;
/// a place's details held describe it.
#[test]
fn a_scans_answers_are_harvested() {
	let (dir, held, s) = (Dir::new("scan_harvest"), Answers::default(), setup(20));
	testing::fixture(&dir.0).unwrap();
	let now = SystemTime::now();
	for a in asks(&s, &work(&dir, &held, now)) {
		held.answer(&a, ids(&["rival", "me"]), now);
	}
	for a in asks(&s, &work(&dir, &held, now)) {
		let Ask::Details { id, .. } = &a else { panic!("only details are left: {a:?}") };
		held.answer(&a, place(id, "Plomberie"), now);
	}
	assert_eq!(scan::read(&s, &work(&dir, &held, now)).unwrap().places.len(), 2);
	let area = Area::Point {
		slug: "around".into(),
		country: Country::FR,
		center: testing::CENTER,
		radius_m: 3000.,
		sampling: Sampling::Lattice,
	};
	let e = gmaps_scan::harvest(&[area], &Work::at(&dir.0, Box::new(held.clone()))).unwrap();
	let from: Vec<Region> = e.iter().flat_map(|e| &e.rankings).map(|r| r.from).collect();
	assert_eq!(from.len(), 16, "{from:?}");
	assert!(from.iter().all(|r| matches!(r, Region::Node(..))));
	assert!(e[0].shops.iter().any(|s| s.id == "rival"), "the details held describe the rival");
}

fn maps(depth: u8) -> Setup {
	Setup {
		source: Source::MapsPack {
			zoom: 15,
			device: Device::Mobile,
			language: "fr".into(),
		},
		..setup(depth)
	}
}

fn item(kind: &str, rank: u64, id: Option<&str>, title: &str) -> serde_json::Value {
	json!({"type": kind, "rank_group": rank, "place_id": id, "cid": "4242", "title": title, "latitude": 45.75, "longitude": 4.84, "rating": {"value": 4.8, "votes_count": 312}, "category": "Plumber"})
}

/// A Maps pack scan asks one SERP per cell to its depth, centred on the point, and reads Maps' organic
/// order from it, ads left out, each place as the SERP describes it: it asks no place's details.
#[test]
fn a_maps_pack_scan_reads_the_organic_pack_from_one_serp_per_cell() {
	let (dir, held, s) = (Dir::new("scan_maps"), Answers::default(), maps(20));
	let now = SystemTime::now();
	let first = asks(&s, &work(&dir, &held, now));
	assert_eq!(first.len(), 16);
	assert_eq!(s.searches().at_most, 16, "one SERP is the whole depth");
	let p0 = s.points()[0].at;
	let body: serde_json::Value = serde_json::from_str(first[0].body()).unwrap();
	assert_eq!(body[0]["location_coordinate"], format!("{},{},15z", p0[0], p0[1]));
	assert_eq!((&body[0]["device"], &body[0]["depth"], &body[0]["language_code"]), (&json!("mobile"), &json!(20), &json!("fr")));
	let serp = json!({"status_code": 20000, "tasks": [{"status_code": 20000, "result": [{"items": [
		item("maps_search", 2, Some("me"), "Plomberie Moi"),
		item("maps_paid_item", 1, Some("ad"), "An ad"),
		item("maps_search", 1, None, "No place id"),
		item("maps_search", 3, Some("rival"), "Rival"),
	]}]}]});
	for a in &first {
		assert!(matches!(a, Ask::Serp { .. }), "{a:?}");
		held.answer(a, serp.clone(), now);
	}
	assert_eq!(asks(&s, &work(&dir, &held, now)), [], "nothing lacking: the SERP describes its places");
	let read = scan::read(&s, &work(&dir, &held, now)).unwrap();
	assert_eq!(read.rank("me", 0, 0), Some(Rank::At(2)));
	assert_eq!(read.rank("ad", 0, 0), Some(Rank::Past), "an ad is no place in the pack");
	assert_eq!(read.cells[0][0].as_ref().unwrap().ids, ["cid:4242", "me", "rival"]);
	let me = read.places.iter().find(|p| p.id == "me").unwrap();
	assert_eq!((me.name.as_str(), me.rating, me.reviews), ("Plomberie Moi", Some(4.8), 312));
}

/// Two scans of one grid agree as Spearman's ρ over the points both answered; scans of different grids
/// are not compared.
#[test]
fn two_sources_agree_as_spearman_over_the_points_both_answered() {
	let read = |s: Setup, ranks: &[usize]| {
		let mut cells = vec![vec![None; 9]; 2];
		for (p, r) in ranks.iter().enumerate() {
			let mut ids: Vec<String> = (1..*r).map(|i| format!("x{i}")).collect();
			ids.push("me".into());
			cells[0][p] = Some(Answer { ids, fetched_s: 1_800_000_000 });
		}
		Read { setup: s, cells, places: Vec::new() }
	};
	let places = read(setup(20), &[1, 2, 3, 4, 5]);
	let a = places.agreement(&read(maps(20), &[2, 4, 6, 8, 10]), "me").unwrap();
	assert_eq!((a[0].rho, a[0].points), (Some(1.), 5), "the same order is ρ 1 whatever the ranks");
	assert_eq!((&a[1].term, a[1].rho, a[1].points), (&"fuite d'eau".to_owned(), None, 0), "nothing answered: no ρ");
	assert_eq!(places.agreement(&read(maps(20), &[5, 4, 3, 2, 1]), "me").unwrap()[0].rho, Some(-1.));
	let wider = Setup { spacing_m: 900, ..maps(20) };
	assert_eq!(places.agreement(&read(wider, &[1]), "me"), Err(Incomparable::Grid));
	assert!(Setup { source: Source::MapsPack { zoom: 25, device: Device::Desktop, language: "fr".into() }, ..setup(20) }.check().is_err());
}
