//! DataForSEO's Google Ads tasks, one task a request (gmaps_scan_dataforseo reads its status). A task answered of
//! nothing, or with `result: null`, is Google Ads knowing none of them; a country Google Ads has no criterion for
//! is this ask's refusal. A country is Google Ads' criterion `2000 + its ISO 3166-1 numeric code`.
use gmaps_scan_core::{
	ask::Refused,
	keywords::{Ask, Keyword, Terms},
};
use gmaps_scan_dataforseo::{Account, task};
use serde_json::{Value, json};

const IDEAS: &str = "/v3/keywords_data/google_ads/keywords_for_keywords/live";
const VOLUMES: &str = "/v3/keywords_data/google_ads/search_volume/live";

/// `ask` answered on `account`.
pub(crate) async fn answer(account: &Account, ask: &Ask) -> Result<Vec<Keyword>, Refused> {
	let (path, terms) = match ask {
		Ask::Ideas(t) => (IDEAS, t),
		Ask::Volumes(t) => (VOLUMES, t),
	};
	keywords(&account.asked(path, keywords_body(terms)?).await?)
}

fn keywords_body(k: &Terms) -> Result<Value, Refused> {
	let country = celes::Country::from_alpha2(&k.country).map_err(|_| Refused::Ask(format!("Google Ads has no country {:?}", k.country)))?; //IGNORED_ERROR: celes' error only restates the code
	Ok(json!([{ "keywords": k.keywords, "location_code": 2000 + country.value, "language_code": k.language }]))
}

/// Each keyword a Google Ads task gives, with its volume and competition.
pub(crate) fn keywords(answer: &Value) -> Result<Vec<Keyword>, Refused> {
	let task = task(answer)?;
	let changed = |why: String| Refused::Run(format!("DataForSEO's keyword task no longer reads: {why}"));
	match &task["result"] {
		Value::Null => Ok(Vec::new()), // Google Ads knows none of them
		Value::Array(items) => items
			.iter()
			.map(|i| {
				Ok(Keyword {
					keyword: i["keyword"].as_str().ok_or_else(|| changed(format!("an item names no keyword: {i}")))?.to_owned(),
					volume: i["search_volume"].as_u64(),
					competition: match &i["competition_index"] {
						Value::Null => None,
						c => Some(c.as_u64().and_then(|c| u8::try_from(c).ok()).ok_or_else(|| changed(format!("a competition of {c}")))?),
					},
				})
			})
			.collect(),
		r => Err(changed(format!("its result is not a list: {r}"))),
	}
}
