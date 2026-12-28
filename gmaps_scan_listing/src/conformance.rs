//! What every provider answers alike, each held to it against what it was recorded answering: a listing of a
//! tile and a place in one form whoever answered, Places' ids else `cid:`, the depth read, and which
//! refusals stop a run or sit a key out.
use gmaps_scan_core::{Around, Ask, Fields, Key, Kind, Listed, Listee, Listing, Place, Via, grid::Bbox};
use serde_json::{Value, json};

use crate::{Refused, Spent, dataforseo, places};

const TILE: Bbox = Bbox {
	lat: [45.7595, 45.7685],
	lon: [4.8292, 4.8422],
};

fn recorded(path: &str) -> String {
	std::fs::read_to_string(format!("{}/recorded/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn dataforseo(path: &str) -> Value {
	serde_json::from_str(&recorded(&format!("dataforseo/{path}.json"))).unwrap()
}

fn places(path: &str) -> Value {
	serde_json::from_str(&recorded(&format!("places/{path}.json"))).unwrap()
}

/// What any provider's listing of a tile is: each place once, described, inside the tile, by Places' id or
/// `cid:`, read to the depth asked.
fn lists(l: &Listed, tile: Bbox, depth: u8) {
	assert!(!l.places.is_empty());
	assert!(l.depth >= depth, "{l:?}");
	for (i, p) in l.places.iter().enumerate() {
		let Listee::Place(p) = p else { panic!("a tile is listed described: {p:?}") };
		assert!(p.id.starts_with("ChIJ") || p.id.starts_with("cid:"), "{p:?}");
		assert!(!l.places[..i].iter().any(|q| q.id() == p.id), "{} listed twice", p.id);
		assert!(!p.name.trim().is_empty(), "{p:?}");
		assert!((tile.lat[0]..=tile.lat[1]).contains(&p.at[0]), "{p:?} is outside {tile:?}");
		assert!((tile.lon[0]..=tile.lon[1]).contains(&p.at[1]), "{p:?} is outside {tile:?}");
		assert!(p.rating.is_none_or(|r| (1. ..=5.).contains(&r)), "{p:?}");
		assert!(p.kind.as_ref().is_none_or(|k| k.id().or(k.label()).is_some()), "{p:?}");
	}
}

#[test]
fn every_provider_lists_a_tile_in_one_form() {
	let clermont = Bbox {
		lat: [45.7644585, 45.7770348],
		lon: [3.0689552, 3.0869891],
	};
	let page = places("tile");
	let by_places = places::listed(&[page.clone()], places::listees(&page, Fields::Described).unwrap(), 20);
	lists(&by_places, clermont, 20);
	assert!(!by_places.more, "no page behind it");
	assert!(!by_places.by_maps(), "the API's own list");
	let Listee::Place(p) = &by_places.places[0] else { unreachable!("checked") };
	assert!(matches!(&p.kind, Some(Kind::Type { .. })), "Places describes by its types: {p:?}");

	let serp = dataforseo("tile");
	let by_dataforseo = dataforseo::listed(&serp, Around::Tile(TILE), 100).unwrap();
	lists(&by_dataforseo, TILE, 100);
	assert_eq!(by_dataforseo.places.len(), 8, "the viewport's 31, those inside the tile");
	assert!(by_dataforseo.by_maps());
	assert!(!by_dataforseo.more, "Maps listed 31 of the 100 read: all there is");
	let Listee::Place(p) = &by_dataforseo.places[0] else { unreachable!("checked") };
	assert!(
		matches!(&p.kind, Some(Kind::Category { id: Some(id), .. }) if id.starts_with("gcid:")),
		"Maps describes by a profile's category: {p:?}"
	);
	assert_eq!(
		serde_json::from_value::<Listed>(serde_json::to_value(&by_dataforseo).unwrap()).unwrap(),
		by_dataforseo,
		"one form, held and read back"
	);
}

#[test]
fn a_place_is_described_alike_by_each() {
	let profile = dataforseo::profiled(&dataforseo("profile"), "ChIJ7UObJf7q9EcR1VNERV4k23Q").unwrap();
	assert_eq!(profile.id, "ChIJ7UObJf7q9EcR1VNERV4k23Q");
	assert_eq!((profile.rating, profile.reviews), (Some(4.9), 63));
	assert_eq!(
		profile.kind,
		Some(Kind::Category {
			id: Some("gcid:plumber".into()),
			label: "Plombier".into()
		})
	);
	let category = |id: &str, label: &str| Kind::Category {
		id: Some(id.into()),
		label: label.into(),
	};
	assert_eq!(
		profile.profile.also,
		Some(vec![
			category("gcid:furnace_repair_service", "Service de réparation de chaudières"),
			category("gcid:heating_contractor", "Chauffagiste"),
			category("gcid:sanitation_service", "Service d'assainissement"),
		])
	);
	assert_eq!(profile.profile.stars.map(|s| s.iter().sum::<u32>()), Some(profile.reviews));
	assert!(profile.website.is_some(), "{profile:?}");
	assert!(profile.phone.is_some(), "{profile:?}");
	assert!(profile.address.is_some(), "{profile:?}");
	let listed = dataforseo::listed(&dataforseo("tile"), Around::Tile(TILE), 100).unwrap();
	let in_listing = listed.places.iter().find(|p| p.id() == profile.id).expect("the profile is of a place the tile listed");
	let Listee::Place(in_listing) = in_listing else { unreachable!("described") };
	assert_eq!(
		(&in_listing.name, in_listing.kind.as_ref(), &in_listing.profile.also),
		(&profile.name, profile.kind.as_ref(), &profile.profile.also),
		"a listing and a profile describe one place alike"
	);
	assert!(
		dataforseo::profiled(&dataforseo("profile_sandbox"), "x").is_ok(),
		"the sandbox's made-up profile reads in the same shape"
	);

	let by_places: Place = places::described(&places("tile")["places"][0]).unwrap();
	assert!(by_places.id.starts_with("ChIJ"));
	assert!(!by_places.name.is_empty());
	let also = by_places.profile.also.expect("Places tells a place's types");
	assert!(also.iter().any(|k| k.id() == Some("general_contractor")), "{also:?}");
	assert!(!also.iter().any(|k| k.id() == by_places.kind.as_ref().and_then(Kind::id)), "{also:?}");
}

/// A tile is asked of Maps at the zoom whose measured viewport holds it, the coordinate shifted so the
/// viewport's middle is the tile's; a searcher's circle stands at its own centre.
#[test]
fn a_tile_is_framed_inside_the_measured_viewport() {
	let (at, zoom) = dataforseo::framed(Around::Tile(TILE)).unwrap();
	assert_eq!(
		(format!("{:.7},{:.7}", at[0], at[1]), zoom),
		("45.7640000,4.8277607".to_owned(), 16),
		"as the recording was asked"
	);
	assert_eq!(dataforseo("tile")["tasks"][0]["data"]["location_coordinate"], "45.7640000,4.8277607,16z");
	let near = dataforseo::framed(Around::Near {
		at: [45.764, 4.8357],
		radius_m: 564.,
	})
	.unwrap();
	assert_eq!(near, ([45.764, 4.8357], 15));
	assert!(
		dataforseo::framed(Around::Near {
			at: [45.764, 4.8357],
			radius_m: 1e9
		})
		.is_err(),
		"no viewport holds the globe"
	);
}

/// The viewport pinned is inside the middle 90 % of what a desktop SERP listed about its coordinate, in
/// pixels at its zoom: what Maps listed there is in its view, so the view holds the pin.
#[test]
fn the_viewport_is_where_maps_lists() {
	let serp = dataforseo("desktop");
	let [lat, lng] = [45.764_f64, 4.8357];
	let mpp = 156_543.033_92 * lat.to_radians().cos() / f64::from(1u32 << 15);
	let items = serp["tasks"][0]["result"][0]["items"].as_array().unwrap();
	let mut x: Vec<f64> = items.iter().map(|i| (i["longitude"].as_f64().unwrap() - lng) * 111_320. * lat.to_radians().cos() / mpp).collect();
	let mut y: Vec<f64> = items.iter().map(|i| (i["latitude"].as_f64().unwrap() - lat) * 111_320. / mpp).collect();
	x.sort_by(f64::total_cmp);
	y.sort_by(f64::total_cmp);
	let q = |v: &[f64], p: f64| v[((v.len() - 1) as f64 * p) as usize];
	let v = dataforseo::VIEWPORT;
	assert!(q(&x, 0.05) <= v.west, "{v:?} past {:?}", (q(&x, 0.05), q(&x, 0.95)));
	assert!(v.east <= q(&x, 0.95), "{v:?} past {:?}", (q(&x, 0.05), q(&x, 0.95)));
	assert!(q(&y, 0.05) <= v.south, "{v:?} past {:?}", (q(&y, 0.05), q(&y, 0.95)));
	assert!(v.north <= q(&y, 0.95), "{v:?} past {:?}", (q(&y, 0.05), q(&y, 0.95)));
}

/// Places reads a listing in pages of 20 to the depth: a token behind the last, or a full third, is more.
#[test]
fn places_reads_pages_to_the_depth() {
	let page = |n: usize, token: bool| {
		let mut p = json!({"places": (0..n).map(|i| json!({"id": format!("ChIJ{i}")})).collect::<Vec<_>>()});
		if token {
			p["nextPageToken"] = "T".into();
		}
		p
	};
	let read = |pages: &[Value]| places::listed(pages, Vec::new(), 60).more;
	assert!(read(&[page(20, true)]), "a token behind it");
	assert!(!read(&[page(20, false)]), "no token: all there is");
	assert!(read(&[page(20, true), page(20, true), page(20, false)]), "a full third is cut short");
	assert!(!read(&[page(20, true), page(20, true), page(7, false)]));
	let listing = Listing {
		term: "plombier".into(),
		around: Around::Near {
			at: [45.764, 4.8357],
			radius_m: 500.,
		},
		language: "fr".into(),
	};
	assert_eq!(
		places::first(&listing),
		json!({"textQuery": "plombier", "pageSize": 20, "languageCode": "fr", "locationBias": {"circle": {"center": {"latitude": 45.764, "longitude": 4.8357}, "radius": 500.}}})
	);
	let ask = |depth| Ask::Listing {
		listing: listing.clone(),
		depth,
		fields: Fields::Ids,
		node: None,
	};
	assert_eq!(crate::most(&ask(60), Via::Places).map(|p| p.units), Ok(3));
	assert!(matches!(crate::most(&ask(80), Via::Places), Err(Refused::Run(_))), "past what Places lists");
	assert_eq!(crate::most(&ask(100), Via::DataForSeo).map(|p| p.units), Ok(1), "a task reads a hundred");
}

/// What a task is priced at before it is bought is what DataForSEO billed it; its sandbox bills nothing.
#[test]
fn dataforseo_bills_its_list_price() {
	for (path, usd) in [
		("tile", dataforseo::SERP_USD),
		("mobile", dataforseo::SERP_USD),
		("profile", dataforseo::PROFILE_USD),
		("profile_sandbox", 0.),
	] {
		assert_eq!(dataforseo::billed(&dataforseo(path)), Ok(usd), "{path}");
	}
}

#[test]
fn a_refusal_sits_a_key_out_or_stops_the_run() {
	let spent = places::answered(429, &recorded("places/quota_429.json"));
	let Err(Refused::Key(Spent::Quota { limit, .. })) = &spent else { panic!("{spent:?}") };
	assert_eq!(limit, "SearchTextRequestPerDayPerProject");
	let body = r#"{"error":{"code":429,"message":"Quota exceeded","status":"RESOURCE_EXHAUSTED","details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"RATE_LIMIT_EXCEEDED","metadata":{"consumer":"projects/457304112528","quota_limit":"SearchTextRequestPerDayPerProject","window_start_time":"1796716800","quota_limit_value":"3"}}]}}"#;
	insta::assert_snapshot!(places::answered(429, body).unwrap_err(), @"Google Places' quota is spent: this key's project is allowed 3 by SearchTextRequestPerDayPerProject, until 08:00 UTC. Raise it at https://console.cloud.google.com/apis/api/places.googleapis.com/quotas?project=457304112528");
	let billing = r#"{"error":{"code":403,"status":"PERMISSION_DENIED","details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"BILLING_DISABLED"}]}}"#;
	assert_eq!(places::answered(403, billing), Err(Refused::Key(Spent::Billing)));
	assert!(
		matches!(places::answered(400, r#"{"error":{"message":"API key not valid"}}"#), Err(Refused::Run(_))),
		"another key would make the same mistake"
	);
	assert!(matches!(places::answered(503, "unavailable"), Err(Refused::Ask(_))));
	let mut none = dataforseo("mobile");
	none["tasks"][0]["status_code"] = json!(40102);
	none["tasks"][0]["status_message"] = json!("No Search Results.");
	none["tasks"][0]["result"] = Value::Null;
	assert_eq!(
		dataforseo::listed(&none, Around::Tile(TILE), 100),
		Ok(Listed {
			places: Vec::new(),
			depth: 100,
			more: false
		}),
		"40102: Maps found nothing there, which is no account's"
	);
	assert!(matches!(dataforseo::profiled(&none, "x"), Err(Refused::Ask(_))), "no profile of it");
	for code in [40101, 40103] {
		let mut task = dataforseo("mobile");
		task["tasks"][0]["status_code"] = json!(code);
		assert!(matches!(dataforseo::listed(&task, Around::Tile(TILE), 100), Err(Refused::Ask(_))), "{code}: this task alone");
	}
	for code in [40200, 40210, 40202] {
		let mut task = dataforseo("mobile");
		task["tasks"][0]["status_code"] = json!(code);
		assert!(
			matches!(dataforseo::listed(&task, Around::Tile(TILE), 100), Err(Refused::Run(_))),
			"{code}: the account's balance or rate, a person's to fix"
		);
	}
}

#[test]
fn a_legacy_places_search_is_rekeyed_as_one_listing() {
	let body = json!({"textQuery": "plombier", "pageSize": 20, "locationRestriction": {"rectangle": {"low": {"latitude": 45.7595, "longitude": 4.8292}, "high": {"latitude": 45.7685, "longitude": 4.8422}}}}).to_string();
	let first = json!({"places": (0..20).map(|i| json!({"id": format!("ChIJa{i}")})).collect::<Vec<_>>(), "nextPageToken": "T"});
	let second = json!({"places": [{"id": "ChIJb"}]});
	let (key, held) = crate::rekeyed_listing(&body, &[&first, &second], gmaps_scan_core::Country::FR).unwrap();
	assert_eq!(
		key,
		Key::Listing(Listing {
			term: "plombier".into(),
			around: Around::Tile(TILE),
			language: "fr".into(),
		})
	);
	let held: Listed = serde_json::from_value(held).unwrap();
	assert_eq!((held.places.len(), held.depth, held.more), (21, 40, false));
	assert!(
		crate::rekeyed_listing(&json!({"textQuery": "x", "pageToken": "T"}).to_string(), &[&second], gmaps_scan_core::Country::FR).is_err(),
		"a page after the first is no listing's start"
	);
	let (key, place) = crate::rekeyed_place(
		"https://places.googleapis.com/v1/places/ChIJplace",
		&json!({"id": "ChIJplace", "displayName": {"text": "Plomberie"}, "location": {"latitude": 45.7, "longitude": 4.8}, "primaryTypeDisplayName": {"text": "Plombier"}}),
	)
	.unwrap();
	assert_eq!(key, Key::Place { id: "ChIJplace".into() });
	assert_eq!(serde_json::from_value::<Place>(place).unwrap().name, "Plomberie");
}
