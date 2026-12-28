//! The harness, against corpora with a known answer.
//!
//! A cross-validation harness that silently trains on its own test set still produces a plausible
//! table, and nothing downstream would notice.
use std::time::{Duration, SystemTime};

use gmaps_scan_core::{Feats, Place, Profile, rank::N};
use gmaps_scan_rank::{Corpus, League, fit::Fit};
use gmaps_scan_sources::{Evidence, Observed, Ranking, Region};

/// What a corpus with something to learn is drawn under. Distance is per km.
const TRUE: [f64; N] = [0.5, 1.2, 1.5, -0.3, -0.4];
const TERMS: [&str; 4] = ["plombier", "chauffagiste", "depannage plomberie", "sanitaire"];
const HEADS: [&str; 8] = ["Plomberie", "Chauffage", "Depannage", "Sanitaire", "Renovation", "Artisan", "Installation", "Entretien"];
const BIZ: usize = 12;
const NODES: usize = 60;

fn places() -> Vec<String> {
	vec!["Clermont-Ferrand".to_owned(), "Riom".to_owned()]
}

fn shops() -> Vec<Place> {
	(0..BIZ)
		.map(|i| Place {
			id: format!("p{i}"),
			// every third carries the city in its name, which is the only thing `place_token` reads
			name: format!("{} {} {i}", HEADS[i % HEADS.len()], if i % 3 == 0 { "Clermont" } else { "Sarl" }),
			at: [45.75 + (i % 4) as f64 * 0.012, 3.08 + i.div_euclid(4) as f64 * 0.015],
			address: Some(format!("{i} Rue Verte, 63000 {}", places()[i % 2])),
			rating: (i % 7 != 0).then_some(3.2 + (i % 9) as f64 * 0.2),
			reviews: (i * 7 % 40) as u32 * 3,
			website: None,
			phone: None,
			status: None,
			kind: None,
			profile: Profile::default(),
		})
		.collect()
}

/// Plackett–Luce under `coef` by the Gumbel-max trick: one draw per business, the whole list sorted by
/// `score + gumbel`, which is exactly sampling the ordering without replacement.
fn corpus(coef: [f64; N]) -> Corpus {
	let shops = shops();
	// the same shrinkage target `Corpus` will settle on, or the rating feature is not the one drawn
	let rated: Vec<f64> = shops.iter().filter_map(|p| p.rating).collect();
	let feats = Feats::try_new(rated.iter().sum::<f64>() / rated.len() as f64, &places()).unwrap();
	let mut seed = 0x2545_f491_4f6c_dd1du64;
	let mut next = || {
		seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
		// away from both ends: `ln(0)` would poison the whole ordering
		((seed >> 11) as f64 / (1u64 << 53) as f64).clamp(1e-12, 1. - 1e-12)
	};

	let mut observed = Vec::new();
	for n in 0..NODES {
		let at = [45.70 + (n % 9) as f64 * 0.016, 3.02 + n.div_euclid(9) as f64 * 0.02];
		for term in TERMS {
			let mut keyed: Vec<(f64, &Place)> = shops
				.iter()
				.map(|p| {
					let x = feats.at(&p.into(), term, Some(at));
					let s: f64 = (0..N).map(|i| coef[i] * x[i]).sum();
					(s - (-next().ln()).ln(), p)
				})
				.collect();
			keyed.sort_by(|a, b| b.0.total_cmp(&a.0));
			observed.push(Observed {
				at: SystemTime::UNIX_EPOCH,
				by_maps: n % 2 == 0,
				ranking: Ranking {
					from: Region::Point(at),
					term: term.to_owned(),
					ids: keyed.iter().map(|(_, p)| p.id.clone()).collect(),
				},
			});
		}
	}
	Corpus::try_new(Evidence {
		described: shops.into_iter().map(|p| (p, SystemTime::UNIX_EPOCH + Duration::from_secs(1))).collect(),
		observed,
	})
	.unwrap()
}

#[test]
fn the_table_earns_its_numbers() {
	let corpus = corpus(TRUE);
	assert_eq!(corpus.orderings().len(), NODES * TERMS.len());
	let fit = Fit::from(&corpus);
	for i in 0..N {
		assert!((fit.coef[i] - TRUE[i]).abs() < 0.25, "coefficient {i} came back {:+.3} against {:+.3}", fit.coef[i], TRUE[i]);
	}
	fit.check().unwrap();

	let league = League::run(&corpus).unwrap();
	let flat = &league["FLAT"];
	assert!((flat.loss - 1.).abs() < 1e-9, "counting everyone the same is what a loss is a share of: {flat:?}");
	let fitted = &league["FITTED"];
	assert!(fitted.loss < flat.loss, "{fitted:?}");
	assert!(fitted.top3 > flat.top3, "{fitted:?} against {flat:?}");
	league.check().unwrap();
}

/// Where Google's order is chance, nothing beats counting everyone the same, and what ties everyone gets of
/// the top three what chance would.
#[test]
fn an_order_of_chance_is_won_by_no_one() {
	let league = League::run(&corpus([0.; N])).unwrap();
	assert!((league["FLAT"].top3.unwrap() - 3. / BIZ as f64).abs() < 1e-9, "{:?}", league["FLAT"]);
	assert!(league.check().is_err(), "{:?}", league["FITTED"]);
}
