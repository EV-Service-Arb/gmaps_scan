//! What keyword data's sources answer alike: the keywords in their order, none for an empty result, and
//! which refusals stop a run.
use gmaps_scan_core::{
	LatLng,
	keywords::{Ask, Keyword, Terms},
};
use serde_json::json;

use crate::{Refused, dataforseo};

fn answered(result: serde_json::Value) -> serde_json::Value {
	json!({"status_code": 20000, "tasks_count": 1, "tasks": [{"status_code": 20000, "status_message": "Ok.", "result": result}]})
}

#[test]
fn dataforseo_reads_keywords_and_refuses_as_every_source_does() {
	let ok =
		answered(json!([{"keyword": "plombier lyon", "search_volume": 880, "competition_index": 41}, {"keyword": "plombier pas cher", "search_volume": null, "competition_index": null}]));
	assert_eq!(
		dataforseo::keywords(&ok).unwrap(),
		[
			Keyword {
				keyword: "plombier lyon".into(),
				volume: Some(880),
				competition: Some(41)
			},
			Keyword {
				keyword: "plombier pas cher".into(),
				volume: None,
				competition: None
			}
		]
	);
	assert_eq!(dataforseo::keywords(&answered(serde_json::Value::Null)).unwrap(), [], "Google Ads knows none of them");
	let mut none = ok.clone();
	none["tasks"][0]["status_code"] = json!(40102);
	none["tasks"][0]["status_message"] = json!("No Search Results.");
	none["tasks"][0]["result"] = serde_json::Value::Null;
	assert_eq!(dataforseo::keywords(&none).unwrap(), [], "40102: none found, which is no account's");
	let mut task = ok.clone();
	task["tasks"][0]["status_code"] = json!(40104);
	assert!(matches!(dataforseo::keywords(&task), Err(Refused::Run(_))), "the account, at the task");
	let mut request = ok.clone();
	request["status_code"] = json!(40104);
	assert!(matches!(dataforseo::keywords(&request), Err(Refused::Run(_))), "the account, at the request");
	assert!(
		matches!(dataforseo::keywords(&json!({"status_code": 20000, "tasks_count": 1, "tasks": []})), Err(Refused::Ask(_))),
		"no task, nothing billed"
	);
}

#[test]
fn held_keyword_data_is_rekeyed_as_the_ask_it_answers() {
	let terms = Terms::try_new(&["Plombier Lyon".into(), "plombier".into()], LatLng { lat: 45.764, lng: 4.8357 }, "fr").unwrap();
	let ok = answered(json!([{"keyword": "plombier lyon", "search_volume": 880, "competition_index": 41}]));
	let body = json!([{"keywords": ["plombier", "plombier lyon"], "location_coordinate": "45.764,4.8357", "language_code": "fr"}]).to_string();
	let (ask, held) = crate::rekeyed("https://api.dataforseo.com/v3/keywords_data/google_ads/search_volume/live", &body, &ok)
		.unwrap()
		.unwrap();
	assert_eq!(ask, Ask::Volumes(terms.clone()));
	assert_eq!(held, serde_json::to_value(dataforseo::keywords(&ok).unwrap()).unwrap());
	let once = r#"{"at":{"lat":45.764,"lng":4.8357},"keywords":["plombier","plombier lyon"],"language":"fr","seo":"keyword_ideas"}"#;
	assert_eq!(
		crate::rekeyed("seo:keyword_ideas", once, &held).unwrap(),
		Some((Ask::Ideas(terms), held)),
		"as it was kept beside the Maps pack"
	);
	assert_eq!(crate::rekeyed("pack", "{}", &json!({})).unwrap(), None, "no keyword data's");
}
