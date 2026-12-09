//! A pull, as its host drives it: ask what a study lacks, buy it, ask again until nothing is lacking,
//! then build. Over the `testing` fixture, so it runs offline on real Filosofi rows.
use std::time::{Duration, SystemTime};

use gmaps_scan::{Work, testing};
use gmaps_scan_core::{Area, Ask, Country, Definition, Model, Payload, Reach, Sampling, Searches, grid::Bbox};

use crate::{Answers, Dir, described, listed, plumber, tile};

const WHOLE: Reach = Reach { depth: 60, precision: 0, cut: 0 };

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
			},
			category: Some(plumber()),
		};
		Self { dir, held: Answers::default(), def }
	}

	fn work(&self, since: Option<SystemTime>) -> Work {
		Work::at(&self.dir.0, Box::new(self.held.clone())).since(since)
	}

	fn asks(&self, since: Option<SystemTime>, reach: Reach) -> Vec<Ask> {
		gmaps_scan::load(&self.def).unwrap().asks(&self.work(since), reach).unwrap()
	}

	fn quote(&self, since: Option<SystemTime>, reach: Reach) -> Searches {
		gmaps_scan::load(&self.def).unwrap().quote(&self.work(since), reach).unwrap()
	}

	fn build(&self) -> Payload {
		gmaps_scan::load(&self.def).unwrap().build(&self.work(None)).unwrap()
	}
}

/// `n` places, each `<tag>-<i>`, read to `depth`, more behind them when `more`.
fn page(tag: &str, n: usize, depth: u8, more: bool) -> serde_json::Value {
	listed((0..n).map(|i| described(&format!("{tag}-{i}"), "Plombier", 0)).collect(), depth, more)
}

fn inside(a: Bbox, b: Bbox) -> bool {
	b.lat[0] <= a.lat[0] && a.lat[1] <= b.lat[1] && b.lon[0] <= a.lon[0] && a.lon[1] <= b.lon[1]
}

fn stub() -> serde_json::Value {
	described("stub", "Stub plombier", 10)
}

/// Each round names what the last one's answers do not cover, until none is lacking; the study then
/// opens whole, and is kept where `fit` harvests it.
#[test]
fn a_pull_is_asked_what_lies_behind_each_answer_until_none_is_lacking() {
	let p = Pull::new("pull_rounds");
	let now = SystemTime::now();

	let first = p.asks(None, WHOLE);
	assert!(!first.is_empty(), "nothing is held yet");
	assert!(
		first.iter().all(|a| matches!(a, Ask::Listing { depth: 60, .. })),
		"one listing to the depth down each branch: {first:?}"
	);
	let lacking = p.build().notice.expect("a study lacking searches says so");
	assert_eq!(lacking.missing, Some(first.len()), "{}", lacking.text);

	for (i, a) in first.iter().enumerate() {
		// the first held shallower than the pull reads, as one asked at a shallower reach is
		let (depth, more) = if i == 0 { (20, true) } else { (60, false) };
		p.held.answer(a, listed(vec![stub()], depth, more), now);
	}
	let [again] = p
		.asks(None, WHOLE)
		.try_into()
		.unwrap_or_else(|a: Vec<Ask>| panic!("only the listing held shallower is asked again: {a:?}"));
	assert_eq!(again, first[0]);
	p.held.answer(&again, listed(vec![stub()], 60, false), now);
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
	let filing = |p: &Pull| gmaps_scan::load(&p.def).unwrap().filing(&p.work(None), WHOLE).unwrap();

	let unpulled = filing(&p);
	assert!(unpulled.competitors.is_empty(), "nothing is held to file");
	assert!(unpulled.excluded.is_empty(), "nothing is held to file");
	assert_eq!(unpulled.lacking.first, p.asks(None, WHOLE).len(), "it lacks the whole first round");

	let now = SystemTime::now();
	let rental = described("rental", "Loxam location", 3);
	for a in p.asks(None, WHOLE) {
		p.held.answer(&a, listed(vec![stub(), rental.clone()], 60, false), now);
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

/// The level-0 lattice's listings are held under these keys, to the byte, whatever the depth and the
/// precision a pull reads them at: what the cache holds answers every pull of them.
#[test]
fn a_whole_pull_asks_what_was_always_asked() {
	let p = Pull::new("pull_always");
	let keys: Vec<String> = p.asks(None, WHOLE).into_iter().map(|a| a.key().to_string()).collect();
	assert_eq!(
		keys,
		p.asks(None, Reach { depth: 20, precision: 1, cut: 0 })
			.into_iter()
			.map(|a| a.key().to_string())
			.collect::<Vec<_>>()
	);
	insta::assert_snapshot!(keys.join("\n"), @r#"
	{"around":{"tile":{"lat":[45.7710169,45.7746101],"lon":[3.0622717,3.0674239]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7710169,45.7746101],"lon":[3.0674239,3.0725761]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7710169,45.7746101],"lon":[3.0725761,3.0777283]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7746101,45.7782034],"lon":[3.0571194,3.0622717]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7746101,45.7782034],"lon":[3.0622717,3.0674239]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7746101,45.7782034],"lon":[3.0674239,3.0725761]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7746101,45.7782034],"lon":[3.0725761,3.0777283]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7746101,45.7782034],"lon":[3.0777283,3.0828806]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7782034,45.7817966],"lon":[3.0571194,3.0622717]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7782034,45.7817966],"lon":[3.0622717,3.0674239]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7782034,45.7817966],"lon":[3.0674239,3.0725761]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7782034,45.7817966],"lon":[3.0725761,3.0777283]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7782034,45.7817966],"lon":[3.0777283,3.0828806]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7817966,45.7853899],"lon":[3.0571194,3.0622717]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7817966,45.7853899],"lon":[3.0622717,3.0674239]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7817966,45.7853899],"lon":[3.0674239,3.0725761]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7817966,45.7853899],"lon":[3.0725761,3.0777283]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7817966,45.7853899],"lon":[3.0777283,3.0828806]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7853899,45.7889831],"lon":[3.0622717,3.0674239]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7853899,45.7889831],"lon":[3.0674239,3.0725761]}},"kind":"listing","language":"fr","term":"Plombier"}
	{"around":{"tile":{"lat":[45.7853899,45.7889831],"lon":[3.0725761,3.0777283]}},"kind":"listing","language":"fr","term":"Plombier"}
	"#);
}

/// A pull re-asks what was fetched before it began, so a retry pays for none of what a stopped one bought.
#[test]
fn an_answer_fetched_before_since_is_lacking() {
	let p = Pull::new("pull_since");
	let (then, now) = (SystemTime::now() - Duration::from_secs(3600), SystemTime::now());
	let first = p.asks(None, WHOLE);
	for a in &first {
		p.held.answer(a, listed(vec![stub()], 60, false), then);
	}
	assert!(p.asks(None, WHOLE).is_empty(), "held whole");
	assert_eq!(p.asks(Some(now), WHOLE), first, "a pull since now re-asks everything fetched before it");
	assert!(p.asks(Some(then), WHOLE).is_empty(), "and nothing fetched since");
}

/// A pull at a depth buys each listing to it: one held shallower and cut short is asked again deeper, and
/// one that ended answers any depth.
#[test]
fn depth_is_how_far_a_listing_reads() {
	let p = Pull::new("pull_depth");
	let (shallow, now) = (Reach { depth: 20, precision: 0, cut: 0 }, SystemTime::now());
	let first = p.asks(None, shallow);
	assert_eq!(
		first.iter().map(Ask::key).collect::<Vec<_>>(),
		p.asks(None, WHOLE).iter().map(Ask::key).collect::<Vec<_>>(),
		"the same listings at any depth"
	);
	for (i, a) in first.iter().enumerate() {
		p.held.answer(a, page(&format!("{i}"), 20, 20, i != 0), now);
	}
	assert!(p.asks(None, shallow).is_empty(), "held to the shallow depth");
	let deeper = p.asks(None, WHOLE);
	assert_eq!(deeper.len(), first.len() - 1, "each cut short is asked again, the one that ended is not");
	for (i, a) in deeper.iter().enumerate() {
		assert!(matches!(a, Ask::Listing { depth: 60, .. }), "{a:?}");
		p.held.answer(a, page(&format!("deep{i}"), 45, 60, false), now);
	}
	assert!(p.asks(None, WHOLE).is_empty(), "each listing read to its end");
}

/// A tile holding under the cut's share of the mean demand of the others asked with it is not asked,
/// and dropping one raises that mean, so the rest are read again until none is under it.
#[test]
fn a_pull_asks_no_tile_its_cut_leaves_out() {
	let p = Pull::new("pull_cut");
	let every = p.asks(None, WHOLE);
	let built = p.build();
	let demand = |a: &Ask| {
		let t = tile(a);
		built
			.sampling
			.level(0)
			.iter()
			.find(|n| n.tile == t)
			.expect("asked of a tile of the lattice")
			.demand
			.expect("the plumber's demand is the head count")
	};
	let cut = Reach { cut: 50, ..WHOLE };
	let kept = p.asks(None, cut);
	assert!(!kept.is_empty(), "{} of {} tiles kept", kept.len(), every.len());
	assert!(kept.len() < every.len(), "{} of {} tiles kept", kept.len(), every.len());
	let (n, sum) = (kept.len() as f64, kept.iter().map(demand).sum::<f64>());
	for a in &kept {
		assert!(demand(a) >= 0.5 * (sum - demand(a)) / (n - 1.), "{:?} is under half the others' mean", tile(a));
	}
	for a in every.iter().filter(|a| !kept.iter().any(|k| k.key() == a.key())) {
		assert!(demand(a) < 0.5 * sum / n, "{:?} holds {} and was cut", tile(a), demand(a));
	}
	assert_eq!(p.quote(None, cut).first, kept.len(), "a quote is of what the cut leaves");
	let coarse = |cut| p.asks(None, Reach { cut, precision: -1, ..WHOLE }).len();
	assert!(coarse(50) < coarse(0), "a coarser pull cuts its own tiles");
}

/// Precision 1 refines only the tiles a search was cut short in, into their quadrants: a tile whose
/// search ended answers its quadrants itself.
#[test]
fn precision_refines_only_what_was_cut_short() {
	let p = Pull::new("pull_precision");
	let (fine, now) = (Reach { depth: 20, precision: 1, cut: 0 }, SystemTime::now());
	let first = p.asks(None, fine);
	assert_eq!(
		first.iter().map(Ask::key).collect::<Vec<_>>(),
		p.asks(None, WHOLE).iter().map(Ask::key).collect::<Vec<_>>(),
		"the roots are the level-0 lattice"
	);
	for (i, a) in first.iter().enumerate() {
		p.held.answer(a, page(&format!("{i}"), 20, 20, i == 0), now);
	}
	let quadrants = p.asks(None, fine);
	assert_eq!(quadrants.len(), 4, "the one tile cut short, in four: {quadrants:?}");
	let cut = tile(&first[0]);
	for q in &quadrants {
		let r = tile(q);
		assert!(inside(r, cut), "{r:?} is outside {cut:?}");
		assert!(((r.lat[1] - r.lat[0]) * 2. - (cut.lat[1] - cut.lat[0])).abs() < 1e-6, "{r:?} is not a quadrant of {cut:?}");
		assert!(((r.lon[1] - r.lon[0]) * 2. - (cut.lon[1] - cut.lon[0])).abs() < 1e-6, "{r:?} is not a quadrant of {cut:?}");
	}
	for (i, q) in quadrants.iter().enumerate() {
		p.held.answer(q, page(&format!("deep{i}"), 1, 20, false), now);
	}
	assert!(p.asks(None, fine).is_empty(), "every quadrant's listing ended");
	assert!(p.asks(None, Reach { depth: 20, precision: 2, cut: 0 }).is_empty(), "an ended tile answers its own quadrants");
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
	let (coarse, now) = (Reach { depth: 20, precision: -1, cut: 0 }, SystemTime::now());
	let (roots, level0) = (p.asks(None, coarse), p.asks(None, WHOLE));
	assert!(roots.len() < level0.len(), "{} coarse tiles over {} of the lattice", roots.len(), level0.len());
	for a in &level0 {
		let t = tile(a);
		let over = roots.iter().filter(|r| inside(t, tile(r))).count();
		assert_eq!(over, 1, "{t:?} is under {over} coarse tiles");
	}
	for (i, a) in roots.iter().enumerate() {
		p.held.answer(a, page(&format!("{i}"), 3, 20, false), now);
	}
	assert!(p.asks(None, WHOLE).is_empty(), "each tile of the lattice is answered by the ended one over it");
	assert!(p.build().notice.is_none(), "the study is held whole");
}

/// A quote is what this round asks, up to every tile to the precision, and expects what is held to be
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
			at_most: n
		},
		"nothing held"
	);
	assert_eq!(p.quote(None, Reach { depth: 40, precision: 1, cut: 0 }).at_most, n * (1 + 4), "a tile and its quadrants");

	let half = n.div_euclid(2);
	for a in &first[..half] {
		p.held.answer(a, page("half", 1, 60, false), now);
	}
	let partly = p.quote(None, WHOLE);
	assert_eq!(partly.first, n - half);
	assert_eq!(partly.expected, Some((n - half) as f64), "a root nothing is held of costs what the held ones did");

	p.held.answer(&first[half], page("long", 60, 60, true), now);
	for a in &first[half + 1..] {
		p.held.answer(a, page("rest", 1, 60, false), now);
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
	assert_eq!(again.first, n, "a re-ask asks every listing again");
	assert_eq!(again.expected, Some(n as f64), "and is expected to cost what it was answered with");
	assert_eq!(again.at_most, n);
	let finer = p.quote(Some(SystemTime::now()), Reach { depth: 60, precision: 1, cut: 0 });
	assert_eq!(finer.expected, Some((n + 4) as f64), "the one cut short is expected to be refined into its quadrants");
	assert_eq!(p.build().trade.expect("competitors were found").searches, n);
}
