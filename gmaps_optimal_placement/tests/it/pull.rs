//! A pull, as its host drives it: ask what a study lacks, buy it, ask again until nothing is lacking,
//! then build. Over the `testing` fixture, so it runs offline on real Filosofi rows.
use std::time::{Duration, SystemTime};

use gmaps_optimal_placement::{Work, testing};
use gmaps_optimal_placement_core::{Area, Ask, Country, Definition, Model, Payload, Reach, Sampling, Searches, grid::Bbox};

use crate::{Answers, Dir, plumber};

const WHOLE: Reach = Reach { depth: None, precision: 0 };

struct Pull {
	dir: Dir,
	held: Answers,
	def: Definition,
}
impl Pull {
	fn new(name: &str) -> Self {
		let dir = Dir::new(name);
		testing::fixture(&dir.0).unwrap();
		let def = Definition {
			area: Area::Point {
				slug: "clermont-centre".into(),
				country: Country::FR,
				center: testing::CENTER,
				radius_m: testing::RADIUS_M,
				sampling: Sampling::Lattice,
				step_m: None,
			},
			category: Some(plumber()),
			target: None,
		};
		Self { dir, held: Answers::default(), def }
	}

	fn work(&self, since: Option<SystemTime>) -> Work {
		Work::at(&self.dir.0, Box::new(self.held.clone())).since(since)
	}

	fn asks(&self, since: Option<SystemTime>, reach: Reach) -> Vec<Ask> {
		gmaps_optimal_placement::load(&self.def).unwrap().asks(&self.work(since), reach).unwrap()
	}

	fn quote(&self, since: Option<SystemTime>, reach: Reach) -> Searches {
		gmaps_optimal_placement::load(&self.def).unwrap().quote(&self.work(since), reach).unwrap()
	}

	fn build(&self) -> Payload {
		gmaps_optimal_placement::load(&self.def).unwrap().build(&self.work(None)).unwrap()
	}
}

/// `n` places, each `<tag>-<i>`, and a page behind them when `more`.
fn page(tag: &str, n: usize, more: bool) -> serde_json::Value {
	let places: Vec<serde_json::Value> = (0..n)
		.map(
			|i| serde_json::json!({"id": format!("{tag}-{i}"), "displayName": {"text": "Plombier"}, "rating": 4.5, "location": {"latitude": testing::CENTER.lat, "longitude": testing::CENTER.lng}}),
		)
		.collect();
	match more {
		true => serde_json::json!({ "places": places, "nextPageToken": format!("{tag}+") }),
		false => serde_json::json!({ "places": places }),
	}
}

/// The rectangle a sweep search restricts to.
fn rect(a: &Ask) -> Bbox {
	let b: serde_json::Value = serde_json::from_str(&a.body).unwrap();
	let r = &b["locationRestriction"]["rectangle"];
	let at = |c: &str, k: &str| r[c][k].as_f64().unwrap();
	Bbox {
		lat: [at("low", "latitude"), at("high", "latitude")],
		lon: [at("low", "longitude"), at("high", "longitude")],
	}
}

fn inside(a: Bbox, b: Bbox) -> bool {
	b.lat[0] <= a.lat[0] && a.lat[1] <= b.lat[1] && b.lon[0] <= a.lon[0] && a.lon[1] <= b.lon[1]
}

fn stub() -> serde_json::Value {
	serde_json::json!({
		"id": "stub", "displayName": {"text": "Stub plombier"}, "rating": 4.5, "userRatingCount": 10,
		"location": {"latitude": testing::CENTER.lat, "longitude": testing::CENTER.lng},
	})
}

/// Each round names what lies behind the last one's answers, until none is lacking; the study then
/// opens whole, and is kept where `fit` harvests it.
#[test]
fn a_pull_is_asked_what_lies_behind_each_answer_until_none_is_lacking() {
	let p = Pull::new("pull_rounds");
	let now = SystemTime::now();

	let first = p.asks(None, WHOLE);
	assert!(!first.is_empty(), "nothing is held yet");
	assert!(first.iter().all(|a| !a.body.contains("pageToken")), "a first page down each branch: {first:?}");
	let lacking = p.build().notice.expect("a study lacking searches says so");
	assert_eq!(lacking.missing, Some(first.len()), "{}", lacking.text);

	for (i, a) in first.iter().enumerate() {
		let mut answer = serde_json::json!({ "places": [stub()] });
		if i == 0 {
			answer["nextPageToken"] = "more".into();
		}
		p.held.answer(a, answer, now);
	}
	let [behind] = p
		.asks(None, WHOLE)
		.try_into()
		.unwrap_or_else(|a: Vec<Ask>| panic!("only the second page is behind what was answered: {a:?}"));
	assert!(behind.body.contains(r#""pageToken":"more""#), "{behind:?}");
	p.held.answer(&behind, serde_json::json!({ "places": [] }), now);
	assert!(p.asks(None, WHOLE).is_empty(), "the sweep is held whole");

	let built = p.build();
	assert!(built.notice.is_none(), "built of what was answered: {:?}", built.notice);
	assert_eq!(built.trade.as_ref().expect("the sweep found a competitor").pois.len(), 1);
	let opened = Model::try_new(built).expect("a page opens what was built");
	let pressed = opened.traded().expect("on its trade").trade.pressure.iter().filter(|p| **p > 0.).count();
	assert_eq!(pressed, opened.n(), "its one competitor reaches every cell");
	assert!(p.dir.0.join(format!("studies/{}.json", p.def.id())).is_file(), "the definition is kept for `fit`");
}

/// A category is previewed over what is held: Excluded moves a competitor out of its tier and into what
/// it dropped, nothing is bought, and the definition is not kept for `fit`.
#[test]
fn a_filing_moves_what_excluded_drops_and_keeps_nothing() {
	let mut p = Pull::new("pull_filing");
	let filing = |p: &Pull| gmaps_optimal_placement::load(&p.def).unwrap().filing(&p.work(None), WHOLE).unwrap();

	let unpulled = filing(&p);
	assert!(unpulled.competitors.is_empty(), "nothing is held to file");
	assert!(unpulled.excluded.is_empty(), "nothing is held to file");
	assert_eq!(unpulled.lacking.first, p.asks(None, WHOLE).len(), "it lacks the whole first round");

	let now = SystemTime::now();
	let rental = serde_json::json!({
		"id": "rental", "displayName": {"text": "Loxam location"}, "rating": 4.0, "userRatingCount": 3,
		"location": {"latitude": testing::CENTER.lat, "longitude": testing::CENTER.lng},
	});
	for a in p.asks(None, WHOLE) {
		p.held.answer(&a, serde_json::json!({ "places": [stub(), rental.clone()] }), now);
	}
	let held = filing(&p);
	assert_eq!(held.tiers.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Plombier"]);
	assert_eq!(held.competitors.len(), 2, "{:?}", held.competitors);
	assert!(held.excluded.is_empty());
	assert_eq!(held.lacking.first, 0, "the sweep is held whole");

	p.def.category.as_mut().unwrap().excluded.words.push("location".into());
	let staged = filing(&p);
	assert_eq!(staged.competitors.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["stub"]);
	assert_eq!(staged.excluded.iter().map(|c| (c.id.as_str(), c.tier.as_str())).collect::<Vec<_>>(), [("rental", "Plombier")]);
	assert!(!p.dir.0.join(format!("studies/{}.json", p.def.id())).is_file(), "a preview keeps no definition");
}

/// The level-0 lattice at three pages is every search a pull ever asked, to the byte, so the cache
/// keeps answering what was bought before depth and precision were a pull's to choose.
#[test]
fn a_whole_pull_asks_what_was_always_asked() {
	let p = Pull::new("pull_always");
	let bodies: Vec<String> = p.asks(None, WHOLE).into_iter().map(|a| a.body).collect();
	insta::assert_snapshot!(bodies.join("\n"), @r#"
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7746101,"longitude":3.0674239},"low":{"latitude":45.7710169,"longitude":3.0622717}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7746101,"longitude":3.0725761},"low":{"latitude":45.7710169,"longitude":3.0674239}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7746101,"longitude":3.0777283},"low":{"latitude":45.7710169,"longitude":3.0725761}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7782034,"longitude":3.0622717},"low":{"latitude":45.7746101,"longitude":3.0571194}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7782034,"longitude":3.0674239},"low":{"latitude":45.7746101,"longitude":3.0622717}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7782034,"longitude":3.0725761},"low":{"latitude":45.7746101,"longitude":3.0674239}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7782034,"longitude":3.0777283},"low":{"latitude":45.7746101,"longitude":3.0725761}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7782034,"longitude":3.0828806},"low":{"latitude":45.7746101,"longitude":3.0777283}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7817966,"longitude":3.0622717},"low":{"latitude":45.7782034,"longitude":3.0571194}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7817966,"longitude":3.0674239},"low":{"latitude":45.7782034,"longitude":3.0622717}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7817966,"longitude":3.0725761},"low":{"latitude":45.7782034,"longitude":3.0674239}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7817966,"longitude":3.0777283},"low":{"latitude":45.7782034,"longitude":3.0725761}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7817966,"longitude":3.0828806},"low":{"latitude":45.7782034,"longitude":3.0777283}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7853899,"longitude":3.0622717},"low":{"latitude":45.7817966,"longitude":3.0571194}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7853899,"longitude":3.0674239},"low":{"latitude":45.7817966,"longitude":3.0622717}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7853899,"longitude":3.0725761},"low":{"latitude":45.7817966,"longitude":3.0674239}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7853899,"longitude":3.0777283},"low":{"latitude":45.7817966,"longitude":3.0725761}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7853899,"longitude":3.0828806},"low":{"latitude":45.7817966,"longitude":3.0777283}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7889831,"longitude":3.0674239},"low":{"latitude":45.7853899,"longitude":3.0622717}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7889831,"longitude":3.0725761},"low":{"latitude":45.7853899,"longitude":3.0674239}}},"pageSize":20,"textQuery":"Plombier"}
	{"locationRestriction":{"rectangle":{"high":{"latitude":45.7889831,"longitude":3.0777283},"low":{"latitude":45.7853899,"longitude":3.0725761}}},"pageSize":20,"textQuery":"Plombier"}
	"#);
}

/// A pull re-asks what was fetched before it began, so a retry pays for none of what a stopped one bought.
#[test]
fn an_answer_fetched_before_since_is_lacking() {
	let p = Pull::new("pull_since");
	let (then, now) = (SystemTime::now() - Duration::from_secs(3600), SystemTime::now());
	let first = p.asks(None, WHOLE);
	for a in &first {
		p.held.answer(a, serde_json::json!({ "places": [stub()] }), then);
	}
	assert!(p.asks(None, WHOLE).is_empty(), "held whole");
	assert_eq!(p.asks(Some(now), WHOLE), first, "a pull since now re-asks everything fetched before it");
	assert!(p.asks(Some(then), WHOLE).is_empty(), "and nothing fetched since");
}

/// Depth 1 buys a search's first page and nothing behind it; none pages it to its end.
#[test]
fn depth_is_how_many_pages_a_search_goes_down() {
	let p = Pull::new("pull_depth");
	let (shallow, now) = (Reach { depth: Some(1), precision: 0 }, SystemTime::now());
	let first = p.asks(None, shallow);
	assert_eq!(first, p.asks(None, WHOLE), "a first page is one at any depth");
	for (i, a) in first.iter().enumerate() {
		p.held.answer(a, page(&format!("{i}"), 20, true), now);
	}
	assert!(p.asks(None, shallow).is_empty(), "depth 1 buys nothing behind a first page");
	for (n, more) in [(20, true), (5, false)] {
		let behind = p.asks(None, WHOLE);
		assert_eq!(behind.len(), first.len(), "a page behind each");
		for (i, a) in behind.iter().enumerate() {
			assert!(a.body.contains("pageToken"), "{a:?}");
			p.held.answer(a, page(&format!("{i}.{n}"), n, more), now);
		}
	}
	assert!(p.asks(None, WHOLE).is_empty(), "each search paged to its end");
}

/// Precision 1 refines only the tiles a search was cut short in, into their quadrants: a tile whose
/// search ended answers its quadrants itself.
#[test]
fn precision_refines_only_what_was_cut_short() {
	let p = Pull::new("pull_precision");
	let (fine, now) = (Reach { depth: Some(1), precision: 1 }, SystemTime::now());
	let first = p.asks(None, fine);
	assert_eq!(first, p.asks(None, WHOLE), "the roots are the level-0 lattice");
	for (i, a) in first.iter().enumerate() {
		p.held.answer(a, page(&format!("{i}"), 20, i == 0), now);
	}
	let quadrants = p.asks(None, fine);
	assert_eq!(quadrants.len(), 4, "the one tile cut short, in four: {quadrants:?}");
	let cut = rect(&first[0]);
	for q in &quadrants {
		let r = rect(q);
		assert!(inside(r, cut), "{r:?} is outside {cut:?}");
		assert!(((r.lat[1] - r.lat[0]) * 2. - (cut.lat[1] - cut.lat[0])).abs() < 1e-6, "{r:?} is not a quadrant of {cut:?}");
		assert!(((r.lon[1] - r.lon[0]) * 2. - (cut.lon[1] - cut.lon[0])).abs() < 1e-6, "{r:?} is not a quadrant of {cut:?}");
		assert!(!q.body.contains("pageToken"));
	}
	for (i, q) in quadrants.iter().enumerate() {
		p.held.answer(q, page(&format!("deep{i}"), 1, false), now);
	}
	assert!(p.asks(None, fine).is_empty(), "every quadrant's search ended");
	assert!(p.asks(None, Reach { depth: Some(1), precision: 2 }).is_empty(), "an ended tile answers its own quadrants");
	let built = p.build();
	assert!(built.notice.is_none(), "{:?}", built.notice);
	let pois = built.trade.expect("competitors were found").pois;
	assert!(pois.iter().any(|c| c.poi.id == "deep0-0"), "what a quadrant found is on the map");
}

/// A coarser pull asks fewer and larger tiles, each four of the lattice's; once their searches end
/// they answer the lattice under them.
#[test]
fn a_coarser_pull_answers_the_lattice_under_it() {
	let p = Pull::new("pull_coarse");
	let (coarse, now) = (Reach { depth: Some(1), precision: -1 }, SystemTime::now());
	let (roots, level0) = (p.asks(None, coarse), p.asks(None, WHOLE));
	assert!(roots.len() < level0.len(), "{} coarse tiles over {} of the lattice", roots.len(), level0.len());
	for a in &level0 {
		let t = rect(a);
		let over = roots.iter().filter(|r| inside(t, rect(r))).count();
		assert_eq!(over, 1, "{t:?} is under {over} coarse tiles");
	}
	for (i, a) in roots.iter().enumerate() {
		p.held.answer(a, page(&format!("{i}"), 3, false), now);
	}
	assert!(p.asks(None, WHOLE).is_empty(), "each tile of the lattice is answered by the ended one over it");
	assert!(p.build().notice.is_none(), "the study is held whole");
}

/// A quote is what this round asks, up to every tile at the depth, and expects what is held to be
/// asked again as it was answered.
#[test]
fn a_quote_is_what_is_certain_up_to_the_most_it_can_cost() {
	let p = Pull::new("pull_quote");
	let now = SystemTime::now();
	let first = p.asks(None, WHOLE);
	let n = first.len();
	assert_eq!(
		p.quote(None, WHOLE),
		Searches {
			first: n,
			expected: None,
			at_most: 3 * n
		},
		"nothing held"
	);
	assert_eq!(
		p.quote(None, Reach { depth: Some(2), precision: 1 }).at_most,
		n * (2 + 4 * 2),
		"a tile and its quadrants, two pages each"
	);

	let half = n.div_euclid(2);
	for a in &first[..half] {
		p.held.answer(a, page("half", 1, false), now);
	}
	let partly = p.quote(None, WHOLE);
	assert_eq!(partly.first, n - half);
	assert_eq!(partly.expected, Some((n - half) as f64), "a root nothing is held of costs what the held ones did");

	p.held.answer(&first[half], page("long", 20, true), now);
	for a in &first[half + 1..] {
		p.held.answer(a, page("rest", 1, false), now);
	}
	for (n, more) in [(20, true), (5, false)] {
		let [behind] = p.asks(None, WHOLE).try_into().unwrap_or_else(|a: Vec<Ask>| panic!("one search goes on: {a:?}"));
		p.held.answer(&behind, page(&format!("long{n}"), n, more), now);
	}
	assert_eq!(
		p.quote(None, WHOLE),
		Searches {
			first: 0,
			expected: Some(0.),
			at_most: 0
		},
		"held whole"
	);
	let again = p.quote(Some(SystemTime::now()), WHOLE);
	assert_eq!(again.first, n, "a re-ask asks every first page again");
	assert_eq!(again.expected, Some((n + 2) as f64), "and is expected to cost what it was answered with");
	assert_eq!(again.at_most, 3 * n);
	assert_eq!(p.build().trade.expect("competitors were found").searches, n + 2);
}
