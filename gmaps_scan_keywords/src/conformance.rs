//! What keyword data's sources answer alike: the keywords in their order, none for an empty result, and
//! which refusals stop a run.
use gmaps_scan_core::{ask::Refused, keywords::Keyword};
use serde_json::json;

use crate::dataforseo;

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
