//! A Maps SERP saved from DataForSEO, read as a scan of the Maps pack would read it: every point of a 3×3
//! answered with it. `cargo run --example serp_pack -- <serp.json>…`
use std::time::SystemTime;

use gmaps_scan::{Answered, Held, Work, scan};
use gmaps_scan_core::{
	Ask, LatLng,
	grid::Bbox,
	scan::{Device, Setup, Shape, Source},
};

struct Saved(serde_json::Value);
impl Held for Saved {
	fn held(&self, ask: &Ask) -> eyre::Result<Option<(serde_json::Value, SystemTime)>> {
		Ok(matches!(ask, Ask::Serp { .. }).then(|| (self.0.clone(), SystemTime::now())))
	}

	fn every(&self) -> eyre::Result<Vec<Answered>> {
		Ok(Vec::new())
	}

	fn nodes(&self, _: Bbox) -> eyre::Result<Vec<gmaps_scan_core::Node>> {
		Ok(Vec::new())
	}
}

fn main() -> eyre::Result<()> {
	let dir = std::env::temp_dir().join("serp_pack");
	for path in std::env::args().skip(1) {
		let answer: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
		let data = &answer["tasks"][0]["data"];
		let setup = Setup {
			target: None,
			terms: vec!["plombier".into()],
			shape: Shape::Square { side: 3 },
			spacing_m: 500,
			center: LatLng { lat: 45.764, lng: 4.8357 },
			off: Vec::new(),
			depth: data["depth"].as_u64().map_or(100, |d| u8::try_from(d).expect("a SERP's depth is under 256")),
			source: Source::MapsPack {
				zoom: 15,
				device: if data["device"] == "mobile" { Device::Mobile } else { Device::Desktop },
				language: "fr".into(),
			},
		};
		match scan::read(&setup, &Work::at(&dir, Box::new(Saved(answer)))) {
			Err(e) => println!("{path}: {e:#}"),
			Ok(read) => {
				let ids = &read.cells[0][0].as_ref().expect("every point answered").ids;
				let names: Vec<String> = ids.iter().take(5).map(|id| read.places.iter().find(|p| &p.id == id).map_or(id.clone(), |p| format!("{} ({:?}★ {})", p.name, p.rating, p.reviews))).collect();
				println!("{path}: {} ranked, {} described; first: {}", ids.len(), read.places.len(), names.join(" · "));
			}
		}
	}
	Ok(())
}
