//! A competitor's tier is which listing found it: the trade's (its name, each keyword) file under tier 1,
//! then each additional category's name under its own, the first that found it winning; Excluded is
//! checked before any of them, each of its vocabularies against places described in it.
use std::collections::BTreeMap;

use gmaps_scan_core::{Additional, Category, Country, Excluded, Gcid, Keyword, LatLng, Node};
use gmaps_scan_sources::{Frame, Work, poi};

use crate::{Answers, WHOLE, listed, term};

const AT: LatLng = LatLng { lat: 45.7797, lng: 3.0863 };

fn gcid(id: &str, name: &str) -> Gcid {
	Gcid { id: id.into(), name: name.into() }
}

/// Described by a Places type, or by nothing where `primary` is empty.
fn place(id: &str, name: &str, primary: &str) -> serde_json::Value {
	let kind = match primary {
		"" => serde_json::Value::Null,
		t => serde_json::json!({"type": {"id": t, "label": null}}),
	};
	crate::place(id, name, [AT.lat, AT.lng], kind)
}

/// Described by a Business Profile category.
fn profiled(id: &str, name: &str, gcid: &str) -> serde_json::Value {
	crate::place(id, name, [AT.lat, AT.lng], serde_json::json!({"category": {"id": gcid, "label": "Quincaillerie"}}))
}

#[test]
fn a_competitor_is_tiered_by_the_search_that_found_it() {
	let dir = std::env::temp_dir().join(format!("gmaps_scan_test_tiers_{}", std::process::id()));
	if dir.exists() {
		std::fs::remove_dir_all(&dir).unwrap(); // a killed run's
	}
	let held = Answers::default();
	let category = Category {
		trade: gcid("gcid:plumber", "Plombier"),
		country: Country::FR,
		additional: vec![
			Additional {
				google: gcid("gcid:general_contractor", "Entreprise générale"),
				weight: 0.3,
			},
			Additional {
				google: gcid("gcid:electrician", "Électricien"),
				weight: 0.2,
			},
		],
		keywords: vec![
			Keyword {
				text: "plombier".into(),
				weight: Some(1.),
			},
			Keyword {
				text: "chauffagiste".into(),
				weight: Some(0.5),
			},
			Keyword {
				text: "fuite d'eau".into(),
				weight: None,
			},
		],
		excluded: Excluded {
			words: vec!["magasin".into()],
			types: vec!["hardware_store".into()],
			categories: vec!["gcid:hardware_store".into()],
		},
		demand: None,
	};
	let frame = Frame {
		center: [AT.lat, AT.lng],
		radius_m: 300.,
	};
	let node = [Node {
		at: frame.center,
		tile: frame.bbox(),
		step_m: 600.,
		raw_m: 600.,
	}];
	let work = Work::at(&dir, Box::new(held.clone()));

	let asked = poi::cached(&category, node.to_vec().into(), &work).unwrap().asks(WHOLE, &[node[0].tile]).unwrap();
	let mut queries: Vec<String> = Vec::new();
	for a in &asked {
		if !queries.iter().any(|q| q == term(a)) {
			queries.push(term(a).to_owned());
		}
	}
	assert_eq!(
		queries,
		["Plombier", "chauffagiste", "fuite d'eau", "Entreprise générale", "Électricien"],
		"the trade's name, its keywords but the one that is its name, then each additional's name"
	);

	let answers = BTreeMap::from([
		(
			"Plombier",
			vec![
				place("a", "Dupont SARL", "general_contractor"),
				place("e", "Magasin Dupont", "plumber"),
				place("f", "Plomberie Shop", "hardware_store"),
				profiled("g", "Plomberie Brico", "gcid:hardware_store"),
				profiled("h", "Plomberie Dépôt", "gcid:plumber"),
				place("j", "Quincaillerie typée", "gcid:hardware_store"),
			],
		),
		("chauffagiste", vec![place("b", "Martin", "electrician")]),
		("fuite d'eau", vec![place("i", "Express", "")]),
		("Entreprise générale", vec![place("b", "Martin", "electrician"), place("c", "Bati Pro", "plumber")]),
		("Électricien", vec![place("c", "Bati Pro", "plumber"), place("d", "Plombier Volt", "plumber")]),
	]);
	for a in &asked {
		held.answer(a, listed(&answers[term(a)], false));
	}

	let inv = poi::cached(&category, node.to_vec().into(), &work).unwrap();
	assert!(
		inv.asks(WHOLE, &[node[0].tile]).unwrap().is_empty(),
		"every search is answered: {:?}",
		inv.asks(WHOLE, &[node[0].tile]).unwrap()
	);
	let tiers: BTreeMap<&str, &str> = inv.pois.iter().map(|p| (p.id.as_str(), p.tier.as_str())).collect();
	assert_eq!(
		tiers,
		BTreeMap::from([
			("a", "Plombier"),            // the trade's name found it; its type is no tier's
			("h", "Plombier"),            // a category no one excluded
			("j", "Plombier"),            // a Places type spelled as a gcid is no category's
			("b", "Plombier"),            // a keyword found it before an additional did
			("i", "Plombier"),            // an unweighted keyword is still a trade search word
			("c", "Entreprise générale"), // the first additional to find it
			("d", "Électricien"),         // its name and type say plumber, but only this search found it
		]),
		"e is excluded by a word in its name, f by its Places type and g by its Business Profile category, before any tier"
	);
	if dir.exists() {
		std::fs::remove_dir_all(&dir).unwrap();
	}
}
