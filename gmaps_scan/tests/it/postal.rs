//! A study's cells filed under their postal codes, over the `testing` fixture: offline, on real
//! Filosofi rows and the commune list's real outlines.
use gmaps_scan::{Work, testing};
use gmaps_scan_core::{Area, Country, Definition, Sampling};

use crate::{Answers, Dir, plumber};

#[test]
fn a_study_s_cells_sum_into_the_postal_codes_of_their_communes() {
	let dir = Dir::new("postal");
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
	let work = Work::at(&dir.0, Box::new(Answers::default()));
	let study = gmaps_scan::load(&def).unwrap();
	let postal = study.postal(&work).unwrap();
	let payload = study.build(&work).unwrap();

	let codes: Vec<&str> = postal.areas.iter().map(|a| a.code.as_str()).collect();
	assert_eq!(codes, ["63000", "63100", "63400"], "Clermont-Ferrand's and Chamalières'");
	let clermont: Vec<_> = postal.areas.iter().filter(|a| a.code == "63000" || a.code == "63100").collect();
	assert_eq!(clermont.len(), 2, "Clermont-Ferrand is filed under two codes: {codes:?}");
	assert_eq!(
		(&clermont[0].rings, clermont[0].demand),
		(&clermont[1].rings, clermont[1].demand),
		"the same commune, its demand halved between them"
	);
	assert_eq!(postal.areas[2].communes.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Chamalières"]);
	assert_eq!(postal.areas[2].rings.len(), 1, "one commune, one outline");

	let demand: f64 = payload.layers.iter().find(|l| l.name == "Population").unwrap().values.iter().sum(); // the plumber's demand is the head count
	let summed: f64 = postal.areas.iter().map(|a| a.demand.unwrap()).sum::<f64>() + postal.unplaced.demand.unwrap();
	assert!(
		(summed - demand).abs() < 1e-3 * demand,
		"every cell's demand lands in a code or is said unplaced: {summed} of {demand}"
	);
	assert!(postal.unplaced.communes.is_empty(), "every fixture commune is current: {:?}", postal.unplaced);
}
