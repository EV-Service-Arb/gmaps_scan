use gmaps_scan_core::postal::{Commune, Named, postal};

fn square(x: f64, y: f64, side: f64) -> Vec<[f64; 2]> {
	vec![[x, y], [x, y + side], [x + side, y + side], [x + side, y], [x, y]]
}

fn commune(code: &str, postal_codes: &[&str], rings: Vec<Vec<[f64; 2]>>) -> Commune {
	Commune {
		code: code.into(),
		name: format!("c{code}"),
		postal_codes: postal_codes.iter().map(|&p| p.into()).collect(),
		rings,
	}
}

/// Twice the signed area: positive counter-clockwise.
fn area(ring: &[[f64; 2]]) -> f64 {
	ring.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum()
}

#[test]
fn a_code_is_the_union_of_its_communes_and_their_demand() {
	let communes = [
		commune("1", &["10000"], vec![square(0., 0., 1.)]),
		commune("2", &["10000", "20000"], vec![square(1., 0., 1.)]),
		// 3 around 4, which is an enclave of another code
		commune("3", &["30000"], vec![square(5., 5., 3.), square(6., 6., 1.).into_iter().rev().collect()]),
		commune("4", &["40000"], vec![square(6., 6., 1.)]),
	];
	let places: Vec<String> = ["1", "1", "2", "3", "gone"].iter().map(|&p| p.into()).collect();
	let got = postal(&places, Some(&[1., 2., 4., 5., 7.]), &communes).unwrap();

	let codes: Vec<&str> = got.areas.iter().map(|a| a.code.as_str()).collect();
	assert_eq!(codes, ["10000", "20000", "30000"], "the cells' communes' codes; 40000 holds no cell");
	let ten = &got.areas[0];
	assert_eq!(
		ten.communes,
		[
			Named {
				code: "1".into(),
				name: "c1".into()
			},
			Named {
				code: "2".into(),
				name: "c2".into()
			}
		]
	);
	assert_eq!(ten.rings.len(), 1, "the shared edge is inside: {:?}", ten.rings);
	assert_eq!(ten.rings[0].len(), 7, "a closed 2 × 1 rectangle, the shared edge's ends kept");
	assert!(area(&ten.rings[0]) > 0., "outer rings counter-clockwise");
	assert_eq!(ten.demand, Some(1. + 2. + 4. / 2.), "commune 2's demand halved between its codes");
	assert_eq!(got.areas[1].demand, Some(4. / 2.));

	let thirty = &got.areas[2];
	assert_eq!(thirty.rings.len(), 2, "an outline and its hole");
	let (outer, hole) = if area(&thirty.rings[0]).abs() > area(&thirty.rings[1]).abs() {
		(&thirty.rings[0], &thirty.rings[1])
	} else {
		(&thirty.rings[1], &thirty.rings[0])
	};
	assert!(area(outer) > 0., "the hole wound against its outline");
	assert!(area(hole) < 0., "the hole wound against its outline");

	assert_eq!((got.unplaced.communes.as_slice(), got.unplaced.demand), (&["gone".to_owned()][..], Some(7.)));
}

#[test]
fn without_a_demand_none_is_summed() {
	let got = postal(&["1".into()], None, &[commune("1", &["10000"], vec![square(0., 0., 1.)])]).unwrap();
	assert_eq!((got.areas[0].demand, got.unplaced.demand), (None, None));
}
