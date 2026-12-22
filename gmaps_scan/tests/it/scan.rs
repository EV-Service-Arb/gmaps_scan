//! A scan, as its host drives it: ask what it lacks since it began, buy it, ask again until nothing
//! is, then read it. Offline, over answers handed in as a host would have bought them.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gmaps_scan::{Work, scan, testing};
use gmaps_scan_core::{
	Area, Around, Ask, Country, Fields, Listing, Place, Sampling,
	ai::{self, Engine, Said, Tracked},
	pack::{Pack, PackAt},
	scan::{Answer, Device, Incomparable, Rank, Read, Setup, Shape, Source, Target, Verdict},
};
use serde_json::json;

use crate::{Answers, Dir, described, listed, named};

fn setup(depth: u8) -> Setup {
	Setup {
		target: Some(Target {
			place_id: "me".into(),
			name: "Plomberie Moi".into(),
			at: testing::CENTER,
			site: None,
		}),
		terms: vec!["plombier".into(), "fuite d'eau".into()],
		shape: Shape::Square { side: 3 },
		spacing_m: 500,
		center: testing::CENTER,
		off: vec![8],
		depth,
		language: "fr".into(),
		source: Source::Listing,
	}
}

/// What a run buys next, without the cells they answer.
fn asks(s: &Setup, work: &Work) -> Vec<Ask> {
	scan::asks(s, work).unwrap().into_iter().map(|l| l.ask).collect()
}

fn work(dir: &Dir, held: &Answers, since: SystemTime) -> Work {
	Work::at(&dir.0, Box::new(held.clone())).since(Some(since))
}

/// A listing to `depth` naming `ids` alone, all there is.
fn ids(ids: &[&str], depth: u8) -> serde_json::Value {
	listed(ids.iter().map(|id| named(id)).collect(), depth, false)
}

/// Every point asked but those off, each term near the point itself, ids only, to the depth — and from
/// no lattice node, so no study's lattice snaps to it.
#[test]
fn a_scan_asks_each_point_on_for_each_term_ids_only() {
	let (dir, held, s) = (Dir::new("scan_asks"), Answers::default(), setup(20));
	let points = s.points();
	let lacking = scan::asks(&s, &work(&dir, &held, SystemTime::now())).unwrap();
	assert_eq!(lacking.len(), 8 * 2, "{lacking:?}");
	assert_eq!(s.searches().first, lacking.len());
	for l in &lacking {
		let (t, p) = l.cell.expect("a listing answers a cell");
		let Ask::Listing { listing, depth, fields, node } = &l.ask else { panic!("{:?}", l.ask) };
		assert_eq!(
			listing,
			&Listing {
				term: s.terms[t].clone(),
				around: Around::Near {
					at: points[p].at,
					radius_m: s.reach_m()
				},
				language: "fr".into(),
			}
		);
		assert_eq!((*depth, *fields, *node), (20, Fields::Ids, None));
		assert_ne!(p, 8, "a point off is never asked");
	}
}

/// A scan reads only what was answered since it began: what was bought before is asked again, and once
/// that is held nothing is lacking but the places' details.
#[test]
fn a_scan_asks_again_what_was_answered_before_it_began() {
	let (dir, held, s) = (Dir::new("scan_again"), Answers::default(), setup(20));
	let then = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
	for a in asks(&s, &work(&dir, &held, then)) {
		held.answer(&a, ids(&["rival"], 20), then);
	}
	let began = then + Duration::from_secs(60);
	let again = asks(&s, &work(&dir, &held, began));
	assert_eq!(again.iter().filter(|a| matches!(a, Ask::Listing { .. })).count(), 16, "every listing again");
	assert!(scan::read(&s, &work(&dir, &held, began)).unwrap().cells.iter().flatten().all(Option::is_none));
	for a in again.iter().filter(|a| matches!(a, Ask::Listing { .. })) {
		held.answer(a, ids(&["rival", "me"], 20), began + Duration::from_secs(1));
	}
	let left = asks(&s, &work(&dir, &held, began));
	let seen = |id: &str| Ask::Place {
		id: id.into(),
		at: s.points()[0].at,
		language: "fr".into(),
	};
	assert_eq!(left, [seen("me"), seen("rival")], "each place the answers name, from where it was first named");
}

/// A listing held shallower than the scan's depth, and cut short, is asked again to it; one that ends
/// short of the depth is whole.
#[test]
fn a_deeper_scan_asks_again_only_what_was_cut_short() {
	let (dir, held, s) = (
		Dir::new("scan_pages"),
		Answers::default(),
		Setup {
			terms: vec!["plombier".into()],
			..setup(40)
		},
	);
	let now = SystemTime::now();
	let first = asks(&s, &work(&dir, &held, now));
	assert_eq!(first.len(), 8);
	held.answer(&first[0], listed(vec![named("a")], 20, true), now);
	for a in &first[1..] {
		held.answer(a, ids(&["a"], 40), now);
	}
	let behind = asks(&s, &work(&dir, &held, now));
	let listings: Vec<&Ask> = behind.iter().filter(|a| matches!(a, Ask::Listing { .. })).collect();
	assert_eq!(listings, [&first[0]], "{behind:?}");
	held.answer(listings[0], ids(&["a", "me"], 40), now);
	let read = scan::read(&s, &work(&dir, &held, now)).unwrap();
	assert_eq!(read.rank("me", 0, 0), Some(Rank::At(2)));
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
			cited: Vec::new(),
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
/// a place held describes it.
#[test]
fn a_scans_answers_are_harvested() {
	let (dir, held, s) = (Dir::new("scan_harvest"), Answers::default(), setup(20));
	testing::fixture(&dir.0).unwrap();
	let now = SystemTime::now();
	for a in asks(&s, &work(&dir, &held, now)) {
		held.answer(&a, ids(&["rival", "me"], 20), now);
	}
	for a in asks(&s, &work(&dir, &held, now)) {
		let Ask::Place { id, .. } = &a else { panic!("only places are left: {a:?}") };
		held.answer(&a, crate::place(id, "Plomberie", 12), now);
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
	let from: Vec<Around> = e.iter().flat_map(|e| &e.rankings).map(|r| r.from).collect();
	assert_eq!(from.len(), 16, "{from:?}");
	assert!(from.iter().all(|r| matches!(r, Around::Near { .. })));
	assert!(e[0].shops.iter().any(|s| s.id == "rival"), "the place held describes the rival");
}

/// A place a listing described, as DataForSEO's do, is described by it: nothing more is asked of it.
#[test]
fn a_place_a_listing_described_is_asked_no_further() {
	let (dir, held, s) = (Dir::new("scan_described"), Answers::default(), setup(20));
	let now = SystemTime::now();
	for a in asks(&s, &work(&dir, &held, now)) {
		held.answer(&a, listed(vec![described("rival", "Rival", 40), named("me")], 20, false), now);
	}
	let left = asks(&s, &work(&dir, &held, now));
	assert_eq!(
		left,
		[Ask::Place {
			id: "me".into(),
			at: s.points()[0].at,
			language: "fr".into(),
		}],
		"only the place no listing described"
	);
	let read = scan::read(&s, &work(&dir, &held, now)).unwrap();
	assert_eq!(read.places.iter().map(|p| (p.id.as_str(), p.reviews)).collect::<Vec<_>>(), [("rival", 40)]);
}

fn maps(depth: u8) -> Setup {
	Setup {
		source: Source::MapsPack { zoom: 15, device: Device::Mobile },
		..setup(depth)
	}
}

fn packed(id: &str, name: &str) -> Place {
	Place {
		id: id.into(),
		name: name.into(),
		at: [45.75, 4.84],
		address: None,
		rating: Some(4.8),
		reviews: 312,
		website: None,
		phone: None,
		status: None,
		kind: Some(gmaps_scan_core::Kind::Category { id: None, label: "Plumber".into() }),
	}
}

/// A Maps pack scan asks one pack per cell to its depth, centred on the point, and reads its order from
/// it, each place as the pack describes it: it asks no place.
#[test]
fn a_maps_pack_scan_reads_the_pack_one_ask_per_cell() {
	let (dir, held, s) = (Dir::new("scan_maps"), Answers::default(), maps(20));
	let now = SystemTime::now();
	let first = asks(&s, &work(&dir, &held, now));
	assert_eq!(first.len(), 16);
	assert_eq!(s.searches().at_most, 16, "one ask is the whole depth");
	let p0 = s.points()[0].at;
	assert_eq!(
		first[0],
		Ask::Pack(PackAt {
			term: s.terms[0].clone(),
			at: p0,
			zoom: 15,
			device: Device::Mobile,
			language: "fr".into(),
			depth: 20,
		})
	);
	let pack = serde_json::to_value(Pack {
		places: vec![packed("cid:4242", "No place id"), packed("me", "Plomberie Moi"), packed("rival", "Rival")],
	})
	.unwrap();
	for a in &first {
		assert!(matches!(a, Ask::Pack(_)), "{a:?}");
		held.answer(a, pack.clone(), now);
	}
	assert_eq!(asks(&s, &work(&dir, &held, now)), [], "nothing lacking: the pack describes its places");
	let read = scan::read(&s, &work(&dir, &held, now)).unwrap();
	assert_eq!(read.rank("me", 0, 0), Some(Rank::At(2)));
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
			cells[0][p] = Some(Answer {
				ids,
				fetched_s: 1_800_000_000,
				cited: Vec::new(),
			});
		}
		Read {
			setup: s,
			cells,
			places: Vec::new(),
		}
	};
	let places = read(setup(20), &[1, 2, 3, 4, 5]);
	let a = places.agreement(&read(maps(20), &[2, 4, 6, 8, 10]), "me").unwrap();
	assert_eq!((a[0].rho, a[0].points), (Some(1.), 5), "the same order is ρ 1 whatever the ranks");
	assert_eq!((&a[1].term, a[1].rho, a[1].points), (&"fuite d'eau".to_owned(), None, 0), "nothing answered: no ρ");
	assert_eq!(places.agreement(&read(maps(20), &[5, 4, 3, 2, 1]), "me").unwrap()[0].rho, Some(-1.));
	let wider = Setup { spacing_m: 900, ..maps(20) };
	assert_eq!(places.agreement(&read(wider, &[1]), "me"), Err(Incomparable::Grid));
	assert!(
		Setup {
			source: Source::MapsPack { zoom: 25, device: Device::Desktop },
			..setup(20)
		}
		.check()
		.is_err()
	);
}

/// Where a business loses and to whom: each place ranked above it at a cell, how often, how many of those
/// took a top 3 it lacked, and how much nearer the searcher it stood there.
#[test]
fn a_scan_says_who_outranks_its_target_where() {
	let s = Setup {
		terms: vec!["plombier".into()],
		..setup(20)
	};
	let points = s.points();
	let mut cells = vec![vec![None; 9]];
	let answer = |ids: &[&str]| {
		Some(Answer {
			ids: ids.iter().map(|s| (*s).to_owned()).collect(),
			fetched_s: 1_800_000_000,
			cited: Vec::new(),
		})
	};
	cells[0][0] = answer(&["x", "me"]);
	cells[0][1] = answer(&["x", "y", "me"]);
	cells[0][2] = answer(&["me", "x"]);
	cells[0][6] = answer(&["x"]);
	let x = Place {
		id: "x".into(),
		name: "Plomberie X".into(),
		at: points[0].at,
		address: None,
		rating: Some(4.8),
		reviews: 120,
		website: None,
		phone: None,
		status: None,
		kind: None,
	};
	let read = Read { setup: s, cells, places: vec![x] };
	let above = read.above("me", &[0]);
	assert_eq!(
		above.iter().map(|a| (a.id.as_str(), a.cells, a.takes)).collect::<Vec<_>>(),
		[("x", 3, 1), ("y", 1, 0)],
		"{above:?}"
	);
	// x stands on point 0: 707 m nearer there, level at point 1, 293 m further at point 6; "me" is at the centre
	let nearer = above[0].nearer_m.expect("both points held");
	assert!((nearer - (2. * 500f64.hypot(500.) - 1000.) / 3.).abs() < 1., "{nearer}");
	assert_eq!(above[1].nearer_m, None, "y's point is not held");
}

/// An answers scan asks each term of the engine, at the point where it takes one and else of its country
/// from a setup of one point, and reads who each answer names in order and what it cites.
#[test]
fn an_answers_scan_reads_who_each_answer_names() {
	let (dir, held) = (Dir::new("scan_answers"), Answers::default());
	let rival = Tracked {
		id: "rival".into(),
		name: "Rival & Fils SARL".into(),
		site: Some("https://rival.fr".into()),
	};
	let answers = |engine: Engine, shape: Shape| Setup {
		spacing_m: if engine.at_point() { 500 } else { 0 },
		target: Some(Target {
			site: Some("plomberie-moi.fr".into()),
			..setup(20).target.unwrap()
		}),
		terms: vec!["plombier".into()],
		shape,
		off: Vec::new(),
		source: Source::Answers {
			engine,
			rivals: vec![rival.clone()],
		},
		..setup(20)
	};
	let chat = Engine::ChatGpt { country: "FR".into() };
	assert!(answers(chat.clone(), Shape::Square { side: 3 }).check().is_err(), "a country engine on a grid");
	assert!(
		Setup {
			spacing_m: 500,
			..answers(chat.clone(), Shape::Rings { rings: 0 })
		}
		.check()
		.is_err(),
		"a country engine's spacing"
	);
	let s = answers(chat.clone(), Shape::Rings { rings: 0 });
	let now = SystemTime::now();
	let first = asks(&s, &work(&dir, &held, now));
	assert_eq!(
		first,
		[Ask::Answer(ai::Ask {
			engine: chat,
			prompt: "plombier".into(),
			language: "fr".into(),
			at: None,
		})]
	);
	let said = Said {
		text: "1. **Rival et Fils** — rapide. 2. [Plomberie Moi](https://www.plomberie-moi.fr/) 3. Autre Plombier".into(),
		named: vec![ai::Named {
			name: "Autre Plombier".into(),
			urls: Vec::new(),
		}],
		cited: vec!["https://www.plomberie-moi.fr/".into(), "https://pagesjaunes.fr/x".into()],
	};
	held.answer(&first[0], serde_json::to_value(&said).unwrap(), now);
	assert_eq!(asks(&s, &work(&dir, &held, now)), []);
	let read = scan::read(&s, &work(&dir, &held, now)).unwrap();
	let cell = read.cells[0][0].as_ref().unwrap();
	assert_eq!(cell.ids, ["rival", "me", "named:Autre Plombier"]);
	assert_eq!(read.rank("me", 0, 0), Some(Rank::At(2)));
	assert_eq!(read.label("named:Autre Plombier").as_deref(), Some("Autre Plombier"));
	assert_eq!(read.label("rival").as_deref(), Some("Rival & Fils SARL"));
	assert_eq!((read.cited_in("me", &[0]), read.cited_in("rival", &[0])), (Some(1), Some(0)));
	assert_eq!(read.sources(&[0]).iter().map(|c| c.host.as_str()).collect::<Vec<_>>(), ["pagesjaunes.fr", "plomberie-moi.fr"]);

	let s = answers(Engine::AiMode, Shape::Square { side: 3 });
	let lacking = asks(&s, &work(&dir, &held, now));
	assert_eq!(lacking.len(), 9);
	let Ask::Answer(a) = &lacking[4] else { panic!("{:?}", lacking[4]) };
	assert_eq!(a.at, Some(s.points()[4].at));
}
