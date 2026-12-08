//! Every ordering a host holds, each read off its own request: the rectangle its body is restricted
//! to or the circle it is biased to, its `textQuery` the term, its pages chained by `nextPageToken`.
//! A place's details held describe it, as a search's answer does.
use std::{collections::HashMap, time::SystemTime};

use eyre::{Result, WrapErr, bail, ensure};
use gmaps_scan_core::{SEARCH_TEXT, grid::Bbox, rank::Shop};
use indexmap::IndexMap;

use crate::{Answered, Ranking, Region, Work};

pub struct Harvest {
	/// One per version of a first page held, of something, with the pages asked after it.
	pub rankings: Vec<Ranking>,
	/// Every operational place an answer describes, as the freshest describing it does. One an answer
	/// only names (an ids-only mask) is not here.
	pub shops: Vec<Shop>,
	/// Pages asked after a first page no version held hands their token: not an ordering from its top.
	pub orphans: usize,
}

pub fn held(work: &Work) -> Result<Harvest> {
	let answered = work.every()?;
	let mut firsts: Vec<(serde_json::Value, &Answered)> = Vec::new();
	let mut after: HashMap<String, Vec<(serde_json::Value, &Answered)>> = HashMap::new();
	let mut described: IndexMap<&str, (&serde_json::Value, SystemTime)> = IndexMap::new();
	for a in &answered {
		if let Some(e) = a.answer.get("error") {
			bail!("Places {} {}: {e}", a.url, a.body);
		}
		if a.url != SEARCH_TEXT {
			if a.answer.get("displayName").is_some() {
				let id = a.answer["id"].as_str().ok_or_else(|| eyre::eyre!("{} answered without an id", a.url))?;
				if described.get(id).is_none_or(|(_, at)| *at < a.at) {
					described.insert(id, (&a.answer, a.at));
				}
			}
			continue;
		}
		for p in places(a)? {
			let id = p["id"].as_str().ok_or_else(|| eyre::eyre!("Places returned a result without an id: {p}"))?;
			if p.get("displayName").is_some() && described.get(id).is_none_or(|(_, at)| *at < a.at) {
				described.insert(id, (p, a.at));
			}
		}
		let mut body: serde_json::Value = serde_json::from_str(&a.body).wrap_err_with(|| format!("a held search's body is not JSON: {}", a.body))?;
		let token = body
			.as_object_mut()
			.ok_or_else(|| eyre::eyre!("a held search's body is not an object: {}", a.body))?
			.remove("pageToken");
		match token {
			None => firsts.push((body, a)),
			Some(t) => after
				.entry(t.as_str().ok_or_else(|| eyre::eyre!("{}: a page token is a string", a.body))?.to_owned())
				.or_default()
				.push((body, a)),
		}
	}
	firsts.sort_by(|x, y| x.1.at.cmp(&y.1.at).then_with(|| x.1.body.cmp(&y.1.body)));

	let mut rankings = Vec::new();
	let mut chained: Vec<&str> = Vec::new();
	for (body, a) in &firsts {
		let mut ids = ids_of(a)?;
		let mut next = a.answer["nextPageToken"].as_str();
		while let Some((t, pages)) = next.and_then(|t| after.get_key_value(t)) {
			// a page token is asked once; two versions of one are the same page asked again
			let (b, p) = pages.iter().min_by_key(|(_, p)| p.at).expect("a token is filed with its page");
			ensure!(b == body, "{} is asked after {}, which is another search", p.body, a.body);
			chained.push(t.as_str());
			ids.extend(ids_of(p)?);
			next = p.answer["nextPageToken"].as_str();
		}
		// an ordering of nothing identifies nothing
		if ids.is_empty() {
			continue;
		}
		rankings.push(Ranking {
			from: region(body)?,
			term: body["textQuery"].as_str().ok_or_else(|| eyre::eyre!("{}: a search with no textQuery", a.body))?.to_owned(),
			ids,
		});
	}

	let mut shops = Vec::new();
	for (id, (p, _)) in described {
		match p["businessStatus"].as_str() {
			None | Some("OPERATIONAL") => {}
			Some(_) => continue,
		}
		let name = p["displayName"]["text"].as_str().ok_or_else(|| eyre::eyre!("Places result {id} has no display name: {p}"))?;
		let (Some(lat), Some(lng)) = (p["location"]["latitude"].as_f64(), p["location"]["longitude"].as_f64()) else {
			bail!("Places result {name:?} has no location: {p}")
		};
		shops.push(Shop {
			id: id.to_owned(),
			name: name.to_owned(),
			n_rev: p["userRatingCount"].as_f64().unwrap_or(0.), // Places omits the count at zero reviews
			rating: p["rating"].as_f64(),
			lat,
			lng,
		});
	}
	Ok(Harvest {
		rankings,
		shops,
		orphans: after.iter().filter(|(t, _)| !chained.contains(&t.as_str())).map(|(_, v)| v.len()).sum(),
	})
}

fn places(a: &Answered) -> Result<&[serde_json::Value]> {
	match a.answer.get("places") {
		None => Ok(&[]), // Places leaves the list out when it found nothing
		Some(p) => Ok(p.as_array().ok_or_else(|| eyre::eyre!("{}: its places are not a list", a.body))?),
	}
}

fn ids_of(a: &Answered) -> Result<Vec<String>> {
	places(a)?
		.iter()
		.map(|p| p["id"].as_str().map(str::to_owned).ok_or_else(|| eyre::eyre!("Places returned a result without an id: {p}")))
		.collect()
}

fn region(body: &serde_json::Value) -> Result<Region> {
	let at = |p: &serde_json::Value| Some([p["latitude"].as_f64()?, p["longitude"].as_f64()?]);
	if let Some(r) = body.pointer("/locationRestriction/rectangle") {
		let (Some(lo), Some(hi)) = (at(&r["low"]), at(&r["high"])) else {
			bail!("{body}: a rectangle without its corners")
		};
		return Ok(Region::Tile(Bbox {
			lat: [lo[0], hi[0]],
			lon: [lo[1], hi[1]],
		}));
	}
	if let Some(c) = body.pointer("/locationBias/circle") {
		let (Some(center), Some(radius)) = (at(&c["center"]), c["radius"].as_f64()) else {
			bail!("{body}: a circle without its centre or radius")
		};
		return Ok(Region::Node(center, radius));
	}
	bail!("{body}: a search neither restricted to a rectangle nor biased to a circle")
}
