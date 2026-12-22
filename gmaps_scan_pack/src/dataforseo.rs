//! DataForSEO's live Google Maps SERP, one task a request (gmaps_scan_dataforseo reads its status). A task
//! answered of nothing, or with `items: null`, is Maps listing nothing there.
use eyre::WrapErr;
use gmaps_scan_core::{
	Kind, Place, Status,
	ask::Refused,
	pack::{Pack, PackAt},
};
use gmaps_scan_dataforseo::{Account, task};
use serde_json::{Value, json};

const MAPS: &str = "/v3/serp/google/maps/live/advanced";
/// Where a pack was once kept under DataForSEO's own request.
const LEGACY: &str = "https://api.dataforseo.com/v3/serp/google/maps/live/advanced";

/// The pack `at` asks, answered on `account`.
pub(crate) async fn pack(account: &Account, at: &PackAt) -> Result<Pack, Refused> {
	read(&account.asked(MAPS, maps_body(at)).await?)
}

fn maps_body(
	PackAt {
		term,
		at,
		zoom,
		device,
		language,
		depth,
	}: &PackAt,
) -> Value {
	json!([{
		"keyword": term,
		"location_coordinate": format!("{},{},{zoom}z", at[0], at[1]),
		"language_code": language,
		"device": device,
		"depth": depth,
	}])
}

/// A Maps SERP's organic places in its order: Places' id, else `cid:` and Google's CID where Maps gives
/// it none; each as its item describes it.
pub(crate) fn read(answer: &Value) -> Result<Pack, Refused> {
	let task = task(answer)?;
	let changed = |why: String| Refused::Run(format!("DataForSEO's SERP no longer reads as a pack: {why}"));
	let items = match &task["result"][0]["items"] {
		Value::Null => return Ok(Pack::default()), // Maps found nothing there
		items => items.as_array().ok_or_else(|| changed(format!("its items are not a list: {items}")))?,
	};
	let mut organic: Vec<&Value> = items.iter().filter(|i| i["type"] == "maps_search").collect();
	organic.sort_by_key(|i| i["rank_group"].as_u64());
	let places = organic.into_iter().map(|i| described(i).map_err(changed)).collect::<Result<_, _>>()?;
	Ok(Pack { places })
}

pub(crate) fn rekeyed(url: &str, body: &str, answer: &Value) -> eyre::Result<Option<(PackAt, Value)>> {
	let parsed: Value = serde_json::from_str(body).wrap_err_with(|| format!("{url}: its body is not JSON: {body}"))?;
	match url {
		// as a pack was kept while it was one of several asks
		"seo:maps_pack" => {
			let mut ask = parsed;
			ask.as_object_mut().ok_or_else(|| eyre::eyre!("{url}: {body} is not an ask"))?.remove("seo");
			Ok(Some((
				serde_json::from_value(ask).wrap_err_with(|| format!("{url}: {body} is not a pack's ask"))?,
				answer.clone(),
			)))
		}
		LEGACY => {
			let task = &parsed[0];
			let text = |k: &str| task[k].as_str().ok_or_else(|| eyre::eyre!("{url}: no {k} in {body}"));
			let at = text("location_coordinate")?;
			let (point, zoom) = at.rsplit_once(',').ok_or_else(|| eyre::eyre!("{url}: {at} is not a point at a zoom"))?;
			let c: Vec<f64> = point
				.split(',')
				.map(|c| c.parse::<f64>().wrap_err_with(|| format!("{url}: {at} is not a point")))
				.collect::<eyre::Result<_>>()?;
			eyre::ensure!(c.len() == 2, "{url}: {at} is not a point at a zoom");
			let ask = PackAt {
				term: text("keyword")?.to_owned(),
				at: [c[0], c[1]],
				zoom: zoom.strip_suffix('z').and_then(|z| z.parse().ok()).ok_or_else(|| eyre::eyre!("{url}: {at} has no zoom"))?,
				device: serde_json::from_value(task["device"].clone()).wrap_err_with(|| format!("{url}: its device in {body}"))?,
				language: text("language_code")?.to_owned(),
				depth: task["depth"]
					.as_u64()
					.and_then(|d| u8::try_from(d).ok())
					.ok_or_else(|| eyre::eyre!("{url}: no depth in {body}"))?,
			};
			let pack = read(answer).map_err(|e| eyre::eyre!("{url} {body}: a held refusal: {e}"))?;
			Ok(Some((ask, serde_json::to_value(pack)?)))
		}
		_ => Ok(None),
	}
}

/// A SERP item's place: Places' id, else `cid:` and Google's CID.
fn described(i: &Value) -> Result<Place, String> {
	let text = |v: &Value| v.as_str().map(str::to_owned);
	let id = match (i["place_id"].as_str(), i["cid"].as_str()) {
		(Some(id), _) => id.to_owned(),
		(None, Some(cid)) => format!("cid:{cid}"),
		(None, None) => return Err(format!("an item names no place: {i}")),
	};
	Ok(Place {
		name: text(&i["title"]).ok_or_else(|| format!("{id} has no title"))?,
		at: [
			i["latitude"].as_f64().ok_or_else(|| format!("{id} has no latitude"))?,
			i["longitude"].as_f64().ok_or_else(|| format!("{id} has no longitude"))?,
		],
		address: text(&i["address"]),
		rating: i["rating"]["value"].as_f64(),
		reviews: match &i["rating"]["votes_count"] {
			Value::Null => 0, // Maps gives no count where nobody reviewed it
			n => n.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(|| format!("{id}'s review count is {n}"))?,
		},
		website: text(&i["url"]),
		phone: text(&i["phone"]),
		status: match i["work_hours"]["current_status"].as_str() {
			None => None,
			Some("open" | "close") => Some(Status::Operational),
			Some("temporarily_closed") => Some(Status::ClosedTemporarily),
			Some("closed_forever") => Some(Status::ClosedPermanently),
			Some(s) => return Err(format!("{id}'s status is {s:?}")),
		},
		kind: text(&i["category"]).map(|label| Kind::Category {
			id: i["category_ids"][0].as_str().map(|c| format!("gcid:{c}")),
			label,
		}),
		id,
	})
}
