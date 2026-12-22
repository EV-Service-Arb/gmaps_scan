//! Every ordering a host holds, each read off what it is held under: the listing's term and where it is
//! about. A place described, by a listing or its own ask, describes it as the freshest does.
use std::time::SystemTime;

use eyre::{Result, WrapErr};
use gmaps_scan_core::{Key, Listed, Listee, Place, Status, rank::Shop};
use indexmap::IndexMap;

use crate::{Ranking, Work};

pub struct Harvest {
	/// One per version of a listing held, of something.
	pub rankings: Vec<Ranking>,
	/// Every operational place an answer describes, as the freshest describing it does. One an answer
	/// only names is not here.
	pub shops: Vec<Shop>,
}

pub fn held(work: &Work) -> Result<Harvest> {
	let mut answered = work.every()?;
	answered.sort_by(|x, y| x.at.cmp(&y.at).then_with(|| x.key.to_string().cmp(&y.key.to_string())));
	let mut rankings = Vec::new();
	let mut described: IndexMap<String, (Place, SystemTime)> = IndexMap::new();
	let mut describe = |p: Place, at: SystemTime| {
		if described.get(&p.id).is_none_or(|(_, then)| *then < at) {
			described.insert(p.id.clone(), (p, at));
		}
	};
	for a in answered {
		match a.key {
			Key::Listing(l) => {
				let listed: Listed = serde_json::from_value(a.answer).wrap_err_with(|| format!("the answer held under {} is no listing", l.term))?;
				// an ordering of nothing identifies nothing
				if listed.places.is_empty() {
					continue;
				}
				rankings.push(Ranking {
					from: l.around,
					term: l.term,
					ids: listed.places.iter().map(|p| p.id().to_owned()).collect(),
				});
				for p in listed.places {
					if let Listee::Place(p) = p {
						describe(p, a.at);
					}
				}
			}
			Key::Place { id } => describe(serde_json::from_value(a.answer).wrap_err_with(|| format!("the place held as {id} is not one"))?, a.at),
			Key::Pack(_) | Key::Keywords(_) | Key::Answer(_) => {}
		}
	}
	let shops = described
		.into_values()
		.filter(|(p, _)| !matches!(p.status, Some(Status::ClosedTemporarily | Status::ClosedPermanently)))
		.map(|(p, _)| Shop {
			id: p.id,
			name: p.name,
			n_rev: f64::from(p.reviews),
			rating: p.rating,
			lat: p.at[0],
			lng: p.at[1],
		})
		.collect();
	Ok(Harvest { rankings, shops })
}
