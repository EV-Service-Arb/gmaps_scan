//! Every ordering a host holds, each read off what it is held under, and every description of a place.
use std::time::SystemTime;

use eyre::{Result, WrapErr};
use gmaps_scan_core::{Key, Listed, Listee, Place, pack::Pack};

use crate::{Held, Ranking, Region};

/// All that is held of how Google orders places, for a fit to read.
pub struct Evidence {
	/// Every description an answer gave of a place, and when: a place many times over.
	pub described: Vec<(Place, SystemTime)>,
	pub observed: Vec<Observed>,
}

/// One version of an ordering of something.
#[derive(Clone, Debug)]
pub struct Observed {
	pub at: SystemTime,
	/// Google Maps' own list, not the Places API's.
	pub by_maps: bool,
	pub ranking: Ranking,
}

/// Off what is held alone, so it costs nothing.
pub fn harvest(held: &dyn Held) -> Result<Evidence> {
	let mut answered = held.every()?;
	answered.sort_by(|x, y| x.at.cmp(&y.at).then_with(|| x.key.to_string().cmp(&y.key.to_string())));
	let (mut observed, mut described) = (Vec::new(), Vec::new());
	for a in answered {
		let (from, term, by_maps, places) = match a.key {
			Key::Listing(l) => {
				let listed: Listed = serde_json::from_value(a.answer).wrap_err_with(|| format!("the answer held under {} is no listing", l.term))?;
				(Region::from(l.around), l.term, listed.by_maps(), listed.places)
			}
			Key::Pack(p) => {
				let pack: Pack = serde_json::from_value(a.answer).wrap_err_with(|| format!("the answer held under {} is no pack", p.term))?;
				(Region::Point(p.at), p.term, true, pack.places.into_iter().map(Listee::Place).collect())
			}
			Key::Place { id } => {
				described.push((serde_json::from_value(a.answer).wrap_err_with(|| format!("the place held as {id} is not one"))?, a.at));
				continue;
			}
			// no order of Google's places
			Key::Keywords(_) | Key::Answer(_) => continue,
		};
		// an ordering of nothing identifies nothing
		if places.is_empty() {
			continue;
		}
		observed.push(Observed {
			at: a.at,
			by_maps,
			ranking: Ranking {
				from,
				term,
				ids: places.iter().map(|p| p.id().to_owned()).collect(),
			},
		});
		described.extend(places.into_iter().filter_map(|p| match p {
			Listee::Place(p) => Some((p, a.at)),
			Listee::Id(_) => None,
		}));
	}
	Ok(Evidence { described, observed })
}
