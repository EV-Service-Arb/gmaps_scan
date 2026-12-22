//! DataForSEO's AI tasks, live, one task a request (gmaps_scan_dataforseo reads its status). A country is
//! Google's criterion `2000 + its ISO 3166-1 numeric code` for ChatGPT, its alpha-2 for Perplexity; a searcher at
//! a point is there within the least radius DataForSEO takes.
use gmaps_scan_core::{
	ai::{Ask, Engine, Named, Said},
	ask::Refused,
};
use gmaps_scan_dataforseo::{Account, task};
use serde_json::{Value, json};

/// Of Perplexity's answer: what its price is at most.
pub const MAX_OUTPUT_TOKENS: u32 = 2048;
const CHAT_GPT: &str = "/v3/ai_optimization/chat_gpt/llm_scraper/live/advanced";
const GEMINI: &str = "/v3/ai_optimization/gemini/llm_scraper/live/advanced";
const PERPLEXITY: &str = "/v3/ai_optimization/perplexity/llm_responses/live";
const AI_MODE: &str = "/v3/serp/google/ai_mode/live/advanced";
const ORGANIC: &str = "/v3/serp/google/organic/live/advanced";
const RADIUS_M: u32 = 200;
/// AI Mode's map, a searcher's few streets.
const ZOOM: u8 = 17;

/// `ask` answered on `account`.
pub(crate) async fn answer(account: &Account, ask: &Ask) -> Result<Said, Refused> {
	let (path, body) = body(ask)?;
	said(&ask.engine, &account.asked(path, body).await?)
}

fn body(ask: &Ask) -> Result<(&'static str, Value), Refused> {
	let point = |suffix: String| {
		let [lat, lng] = ask.at.expect("a point engine's ask carries its point");
		format!("{lat:.7},{lng:.7},{suffix}")
	};
	let (keyword, language) = (&ask.prompt, &ask.language);
	Ok(match &ask.engine {
		Engine::ChatGpt { country } => {
			let code = celes::Country::from_alpha2(country).map_err(|_| Refused::Ask(format!("ChatGPT is asked of no country {country:?}")))?; //IGNORED_ERROR: celes' error only restates the code
			(CHAT_GPT, json!([{ "keyword": keyword, "location_code": 2000 + code.value, "language_code": language }]))
		}
		Engine::Gemini => (
			GEMINI,
			json!([{ "keyword": keyword, "location_coordinate": point(RADIUS_M.to_string()), "language_code": language }]),
		),
		Engine::Perplexity { country } => (
			PERPLEXITY,
			json!([{ "user_prompt": keyword, "model_name": "sonar", "web_search_country_iso_code": country, "max_output_tokens": MAX_OUTPUT_TOKENS }]),
		),
		Engine::AiMode => (
			AI_MODE,
			json!([{ "keyword": keyword, "location_coordinate": point(format!("{ZOOM}z")), "language_code": language, "device": "mobile" }]),
		),
		Engine::AiOverview => (
			ORGANIC,
			json!([{ "keyword": keyword, "location_coordinate": point(RADIUS_M.to_string()), "language_code": language, "device": "mobile", "load_async_ai_overview": true }]),
		),
	})
}

/// An engine's answer as it said it.
pub(crate) fn said(engine: &Engine, answer: &Value) -> Result<Said, Refused> {
	let result = &task(answer)?["result"][0];
	let changed = |why: String| Refused::Run(format!("DataForSEO's {engine:?} answer no longer reads: {why}"));
	let text = |v: &Value| v.as_str().map(str::to_owned).ok_or_else(|| changed(format!("its text is not text: {v}")));
	let urls = |v: &Value, field: &str| -> Vec<String> { list(v).iter().filter_map(|s| s[field].as_str().map(str::to_owned)).collect() };
	let (text, named, cited) = match engine {
		Engine::ChatGpt { .. } => {
			let mut named: Vec<Named> = list(&result["brand_entities"])
				.iter()
				.map(|b| {
					Ok(Named {
						name: text(&b["title"])?,
						urls: urls(&b["urls"], "url"),
					})
				})
				.collect::<Result<_, Refused>>()?;
			for i in list(&result["items"]).iter().filter(|i| i["type"] == "chat_gpt_local_businesses") {
				for b in list(&i["items"]) {
					named.push(Named {
						name: text(&b["title"])?,
						urls: b["url"].as_str().map(str::to_owned).into_iter().collect(),
					});
				}
			}
			(text(&result["markdown"])?, named, urls(&result["sources"], "url"))
		}
		Engine::Gemini => (text(&result["markdown"])?, Vec::new(), urls(&result["sources"], "url")),
		Engine::Perplexity { .. } => {
			let sections: Vec<&Value> = list(&result["items"])
				.iter()
				.filter(|i| i["type"] == "message")
				.flat_map(|i| list(&i["sections"]))
				.filter(|s| s["type"] == "text")
				.collect();
			let body = sections.iter().map(|s| text(&s["text"])).collect::<Result<Vec<_>, _>>()?.join("\n\n");
			let cited = sections
				.iter()
				.flat_map(|s| urls(&s["annotations"], "url"))
				.chain(urls(&result["search_results"], "url"))
				.collect();
			(body, Vec::new(), cited)
		}
		Engine::AiMode | Engine::AiOverview => match list(&result["items"]).iter().find(|i| i["type"] == "ai_overview") {
			Some(o) => (text(&o["markdown"])?, Vec::new(), urls(&o["references"], "url")),
			None => (String::new(), Vec::new(), Vec::new()), // none shown: it names no one
		},
	};
	let mut seen = std::collections::HashSet::new();
	Ok(Said {
		text,
		named,
		cited: cited.into_iter().filter(|u: &String| seen.insert(u.clone())).collect(),
	})
}

/// A list DataForSEO gives, none where it gives `null` or nothing.
fn list(v: &Value) -> &[Value] {
	v.as_array().map_or(&[], Vec::as_slice)
}
