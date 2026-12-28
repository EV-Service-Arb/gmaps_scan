//! DataForSEO's live Google Maps SERP, one task a request (gmaps_scan_dataforseo reads its status). A task
//! answered of nothing, or with `items: null`, is Maps listing nothing there.
use eyre::WrapErr;
use gmaps_scan_core::{
	ask::Refused,
	pack::{Pack, PackAt},
};
use gmaps_scan_dataforseo::{Account, organic};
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

pub(crate) fn read(answer: &Value) -> Result<Pack, Refused> {
	Ok(Pack { places: organic(answer)? })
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
