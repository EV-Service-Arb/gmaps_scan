//! What every source answers alike, each held to it against what it was recorded answering: Maps' order,
//! ads left out, Places' ids else `cid:`, the depth, an empty listing, and which refusals stop a run.
use gmaps_scan_core::{
	ask::Refused,
	pack::{Pack, PackAt},
	scan::Device,
};
use serde_json::{Value, json};

use crate::{browser, dataforseo};

const LYON: [f64; 2] = [45.764, 4.8357];

fn recorded(path: &str) -> String {
	std::fs::read_to_string(format!("{}/recorded/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn dataforseo(path: &str) -> Value {
	serde_json::from_str(&recorded(&format!("dataforseo/{path}.json"))).unwrap()
}

fn browser(path: &str) -> Result<Pack, Refused> {
	browser::listed(200, &recorded(&format!("browser/{path}.txt"))).map(|places| Pack { places })
}

/// What any source's pack is: each place once, named, near where it was asked, by Places' id or `cid:`.
fn conforms(pack: &Pack, near: [f64; 2]) {
	assert!(!pack.places.is_empty());
	for (i, p) in pack.places.iter().enumerate() {
		assert!(
			p.id.starts_with("ChIJ") || p.id.strip_prefix("cid:").is_some_and(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit())),
			"{p:?}"
		);
		assert!(!pack.places[..i].iter().any(|q| q.id == p.id), "{} listed twice", p.id);
		assert!(!p.name.trim().is_empty(), "{p:?}");
		assert!((p.at[0] - near[0]).abs() < 2., "{p:?} is far from {near:?}");
		assert!((p.at[1] - near[1]).abs() < 2., "{p:?} is far from {near:?}");
		assert!(p.rating.is_none_or(|r| (1. ..=5.).contains(&r)), "{p:?}");
	}
}

fn ids(pack: &Pack) -> Vec<&str> {
	pack.places.iter().map(|p| p.id.as_str()).collect()
}

#[test]
fn every_source_lists_the_organic_pack_in_maps_order() {
	let desktop = dataforseo::read(&dataforseo("desktop")).unwrap();
	conforms(&desktop, LYON);
	assert_eq!(desktop.places.len(), 100, "one SERP to its depth");
	assert_eq!(ids(&desktop)[..2], ["ChIJV1O5eZPr9EcRWJ4Xxj7iDd0", "ChIJSUICBdnr9EcRGw9jT3LRPM8"]);
	let mobile = dataforseo::read(&dataforseo("mobile")).unwrap();
	conforms(&mobile, LYON);
	assert_eq!(mobile.places.len(), 20);

	let desktop = browser("desktop").unwrap();
	conforms(&desktop, LYON);
	assert_eq!(desktop.places.len(), 20, "a page of Maps' list");
	assert_eq!(ids(&desktop)[..2], ["ChIJQ-fNdU7IKQwR9mVgjF-yjYs", "ChIJScyjPS_r9EcRsLpsDa6GFMI"]);
	assert_eq!(desktop.places[0].name, "NBL plomberie");
	assert_eq!((desktop.places[0].rating, desktop.places[0].reviews), (Some(5.), 23));
	conforms(&browser("desktop_at_20").unwrap(), LYON);
	let mobile = browser("mobile").unwrap();
	conforms(&mobile, LYON);
	assert_eq!(mobile.places[0].id, "ChIJSUICBdnr9EcRGw9jT3LRPM8", "a phone's list, in its own order");
	conforms(&browser("mobile_at_20").unwrap(), LYON);
}

#[test]
fn ads_are_left_out_by_every_source() {
	let mut answer = dataforseo("desktop");
	let items = answer["tasks"][0]["result"][0]["items"].as_array_mut().unwrap();
	let mut ad = items[0].clone();
	(ad["type"], ad["rank_group"], ad["place_id"]) = (json!("maps_paid_item"), json!(1), json!("ChIJadvertisedAbove000001"));
	items.insert(0, ad);
	let pack = dataforseo::read(&answer).unwrap();
	assert!(!ids(&pack).contains(&"ChIJadvertisedAbove000001"));
	assert_eq!(pack.places.len(), 100);

	let raw = recorded("browser/ads.txt");
	assert!(raw.contains("Leroy Merlin"), "the recording holds an ad");
	assert!(raw.contains("aclk"), "the recording holds an ad");
	let pack = browser("ads").unwrap();
	conforms(&pack, [48.8566, 2.3522]);
	assert!(pack.places.iter().all(|p| !p.name.contains("Leroy Merlin")), "{:?}", ids(&pack));
}

#[test]
fn a_refusal_is_its_asks_or_its_runs() {
	assert!(matches!(dataforseo::read(&dataforseo("no_task")), Err(Refused::Ask(_))), "20000 with no task bills nothing");
	let mut task = dataforseo("mobile");
	task["tasks"][0]["status_code"] = json!(40104);
	assert!(matches!(dataforseo::read(&task), Err(Refused::Run(_))), "the account, at the task");
	let mut request = dataforseo("mobile");
	request["status_code"] = json!(40104);
	assert!(matches!(dataforseo::read(&request), Err(Refused::Run(_))), "the account, at the request");
	task["tasks"][0]["status_code"] = json!(40501);
	assert!(matches!(dataforseo::read(&task), Err(Refused::Ask(_))), "this task alone");
	let mut none = dataforseo("mobile");
	none["tasks"][0]["result"][0]["items"] = Value::Null;
	assert_eq!(dataforseo::read(&none), Ok(Pack::default()), "Maps listed nothing there");
	let mut none = dataforseo("mobile");
	none["tasks"][0]["status_code"] = json!(40102);
	none["tasks"][0]["status_message"] = json!("No Search Results.");
	none["tasks"][0]["result"] = Value::Null;
	assert_eq!(dataforseo::read(&none), Ok(Pack::default()), "40102: Maps found nothing there, which is no account's");

	assert!(matches!(browser::wall("https://www.google.com/sorry/index?continue=x"), Err(Refused::Run(_))));
	assert_eq!(browser::wall("https://consent.google.com/m?continue=x"), Ok(true), "answered");
	assert_eq!(browser::wall("https://www.google.com/maps/search/x"), Ok(false));
	assert!(matches!(browser::listed(429, ""), Err(Refused::Ask(_))));
	assert!(matches!(browser::listed(200, "<html>"), Err(Refused::Ask(_))));
}

#[test]
fn the_browser_asks_maps_own_list_at_each_offset() {
	for device in ["desktop", "mobile"] {
		let first = recorded(&format!("browser/{device}.url"));
		let next = browser::at_offset(&first, 40).unwrap();
		let pb = url::Url::parse(&next).unwrap().query_pairs().find(|(k, _)| k == "pb").unwrap().1.into_owned();
		assert_eq!((pb.matches("!7i").count(), pb.matches("!8i40").count()), (1, 1), "{pb}");
		assert!(pb.contains("!7i20!8i40"), "{pb}");
		let was = url::Url::parse(&first).unwrap().query_pairs().find(|(k, _)| k == "pb").unwrap().1.into_owned();
		let strip = |s: &str| s.split('!').filter(|t| !t.starts_with("7i") && !t.starts_with("8i")).collect::<Vec<_>>().join("!");
		assert_eq!(strip(&pb), strip(&was), "nothing else moves");
	}
}

#[test]
fn a_held_dataforseo_answer_is_rekeyed_as_the_ask_it_answers() {
	let answer = dataforseo("desktop");
	let body = json!([{"keyword": "plombier", "location_coordinate": "45.764,4.8357,15z", "language_code": "fr", "device": "desktop", "depth": 100}]).to_string();
	let (ask, held) = crate::rekeyed("https://api.dataforseo.com/v3/serp/google/maps/live/advanced", &body, &answer).unwrap().unwrap();
	let lyon = PackAt {
		term: "plombier".into(),
		at: LYON,
		zoom: 15,
		device: Device::Desktop,
		language: "fr".into(),
		depth: 100,
	};
	assert_eq!(ask, lyon);
	assert_eq!(held, serde_json::to_value(dataforseo::read(&answer).unwrap()).unwrap());
	let once = r#"{"at":[45.764,4.8357],"depth":100,"device":"desktop","language":"fr","seo":"maps_pack","term":"plombier","zoom":15}"#;
	assert_eq!(
		crate::rekeyed("seo:maps_pack", once, &held).unwrap(),
		Some((lyon, held.clone())),
		"as it was kept beside keyword data"
	);
	assert!(
		crate::rekeyed("https://api.dataforseo.com/v3/serp/google/maps/live/advanced", &body, &dataforseo("no_task")).is_err(),
		"a refusal is never held"
	);
	assert_eq!(crate::rekeyed("https://places.googleapis.com/v1/places:searchText", "{}", &json!({})).unwrap(), None, "no pack's");
}

/// Maps read live, by the browser: `GMAPS_SCAN_PACK_CHROMIUM` names a Chromium, the patchright driver set up
/// as `browser_manipulation` needs it.
#[tokio::test]
#[ignore = "reads Maps live"]
async fn the_browser_reads_maps_live() {
	let dir = std::env::temp_dir().join(format!("gmaps_scan_pack_live_{}", std::process::id()));
	let packs = crate::Packs::try_from(crate::Config::Browser(crate::Browser {
		chromium: std::env::var("GMAPS_SCAN_PACK_CHROMIUM").expect("a Chromium").into(),
		profile: dir,
		proxy: crate::Proxy::Direct,
	}))
	.unwrap();
	for (device, depth) in [(Device::Desktop, 40), (Device::Mobile, 20)] {
		let at = PackAt {
			term: "plombier".into(),
			at: LYON,
			zoom: 15,
			device,
			language: "fr".into(),
			depth,
		};
		let pack = packs.answer(&at).await.unwrap();
		conforms(&pack, LYON);
		assert_eq!(pack.places.len(), usize::from(depth), "{device:?}");
	}
}
