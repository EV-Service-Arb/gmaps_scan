//! The ranking model, against the frozen Clermont payload.
use gmaps_scan_core::{
	Payload, Trade,
	payload::Poi,
	rank::{self, Biz, DIST, Feats, NAMES},
};

fn payload() -> Payload {
	serde_json::from_str(include_str!("clermont_payload.json")).unwrap()
}

/// The frozen payload is a built study, so it carries the half a trade decides.
fn trade() -> Trade {
	payload().trade.expect("the Clermont fixture is a trade over a location")
}

fn feats() -> Feats {
	let p = payload();
	let rated: Vec<f64> = trade().pois.iter().filter_map(|q| q.poi.rating).collect();
	Feats::try_new(rated.iter().sum::<f64>() / rated.len() as f64, &p.place).unwrap()
}

/// An accent-stripping or containment change shows up here as a diff before it shows up as a map.
#[test]
fn feature_vectors_over_three_shops() {
	let t = trade();
	let f = feats();
	let node = [45.7797, 3.0863];
	let mut s = format!("{:<30} {}\n", "", NAMES.map(|n| format!("{n:>14}")).join(""));
	for name in ["Ecolavage Clermont", "American Car Wash - Clermont-Ferrand Aubière", "EDEO DETAILING"] {
		let q: &Poi = &t.pois.iter().find(|q| q.poi.name == name).unwrap().poi;
		let x = f.at(&Biz::from(q), "lavage auto", Some(node));
		s.push_str(&format!("{:<30} {}\n", name.chars().take(29).collect::<String>(), x.map(|v| format!("{v:>14.4}")).join("")));
	}
	insta::assert_snapshot!(s, @"
	                                log1p_reviews    rating_dev    name_match   place_token   distance_km
	Ecolavage Clermont                     5.4205        0.8156        0.5000        1.0000        1.5487
	American Car Wash - Clermont-          6.7604       -0.0116        0.0000        1.0000        5.0927
	EDEO DETAILING                         0.0000        0.0000        0.0000        0.0000        0.4096
	");
}

/// A rectangle has nobody standing in it, so its orderings carry no distance and can identify none.
#[test]
fn without_a_searcher_there_is_no_distance() {
	let q = &trade().pois[0].poi;
	assert_eq!(feats().at(&Biz::from(q), "lavage auto", None)[DIST], 0.);
	assert!(feats().at(&Biz::from(q), "lavage auto", Some([45.9, 3.3]))[DIST] > 0.);
}

/// More reviews may never make a shop count for less. The scoring path asserts this too; here it is
/// against the committed coefficients.
#[test]
fn strength_rises_with_reviews_and_with_the_name() {
	let rank = rank::Rank::try_new(feats(), rank::COEF).unwrap();
	let terms = [("lavage auto".to_owned(), 1.0)];
	let at = |name: &str, n_rev: f64| {
		rank.strength(
			&Biz {
				name,
				n_rev,
				rating: None,
				lat: 45.78,
				lng: 3.08,
			},
			&terms,
		)
	};
	assert!(at("Aquafix", 200.) > at("Aquafix", 20.), "reviews must not lower a competitor's weight");
	assert!(at("Lavage Auto Aquafix", 20.) > at("Aquafix", 20.), "matching the query must not lower it either");
}
