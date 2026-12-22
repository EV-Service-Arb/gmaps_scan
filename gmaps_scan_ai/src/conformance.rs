//! What every engine's answer reads as: its text, the businesses it names, its sources in order and each once,
//! none for an AI Overview not shown, and which refusals stop a run. Shaped as DataForSEO documents them.
use gmaps_scan_core::{
	ai::{Engine, Named},
	ask::Refused,
};
use serde_json::{Value, json};

use crate::dataforseo::said;

fn answered(result: Value) -> Value {
	json!({"status_code": 20000, "tasks_count": 1, "tasks": [{"status_code": 20000, "status_message": "Ok.", "result": [result]}]})
}

#[test]
fn chat_gpt_names_its_brands_and_local_businesses() {
	let s = said(
		&Engine::ChatGpt { country: "FR".into() },
		&answered(json!({
			"markdown": "**Plomberie Moi** et Rival.",
			"sources": [{"url": "https://a.fr/", "domain": "a.fr"}, {"url": "https://a.fr/", "domain": "a.fr"}, {"url": "https://b.fr/x", "domain": "b.fr"}],
			"brand_entities": [{"title": "Rival", "urls": [{"url": "https://rival.fr/", "domain": "rival.fr"}]}],
			"items": [{"type": "chat_gpt_text"}, {"type": "chat_gpt_local_businesses", "items": [{"title": "Plomberie Moi", "url": "https://moi.fr/", "domain": "moi.fr"}]}],
		})),
	)
	.unwrap();
	assert_eq!(s.text, "**Plomberie Moi** et Rival.");
	assert_eq!(s.cited, ["https://a.fr/", "https://b.fr/x"]);
	assert_eq!(
		s.named,
		[
			Named {
				name: "Rival".into(),
				urls: vec!["https://rival.fr/".into()]
			},
			Named {
				name: "Plomberie Moi".into(),
				urls: vec!["https://moi.fr/".into()]
			},
		]
	);
}

#[test]
fn gemini_perplexity_and_ai_mode_give_text_and_sources() {
	let g = said(&Engine::Gemini, &answered(json!({"markdown": "G", "sources": [{"url": "https://g.fr/", "domain": "g.fr"}]}))).unwrap();
	assert_eq!((g.text.as_str(), g.cited.as_slice(), g.named.len()), ("G", ["https://g.fr/".to_owned()].as_slice(), 0));
	let p = said(
		&Engine::Perplexity { country: "FR".into() },
		&answered(json!({
			"model_name": "sonar",
			"items": [{"type": "message", "sections": [
				{"type": "text", "text": "P1", "annotations": [{"title": "x", "url": "https://p.fr/1"}]},
				{"type": "text", "text": "P2", "annotations": null},
			]}],
			"search_results": [{"url": "https://p.fr/1"}, {"url": "https://q.fr/"}],
			"money_spent": 0.006,
		})),
	)
	.unwrap();
	assert_eq!(
		(p.text.as_str(), p.cited.as_slice()),
		("P1\n\nP2", ["https://p.fr/1".to_owned(), "https://q.fr/".to_owned()].as_slice())
	);
	let m = said(
		&Engine::AiMode,
		&answered(json!({"items": [{"type": "ai_overview", "markdown": "M", "references": [{"source": "S", "domain": "m.fr", "url": "https://m.fr/", "title": "t", "text": "x"}]}]})),
	)
	.unwrap();
	assert_eq!((m.text.as_str(), m.cited.as_slice()), ("M", ["https://m.fr/".to_owned()].as_slice()));
}

#[test]
fn an_ai_overview_not_shown_names_no_one() {
	let o = said(
		&Engine::AiOverview,
		&answered(json!({"items": [{"type": "organic", "url": "https://x.fr/"}, {"type": "local_pack", "cid": "1"}]})),
	)
	.unwrap();
	assert_eq!((o.text.as_str(), o.cited.len(), o.named.len()), ("", 0, 0));
}

#[test]
fn an_answer_that_no_longer_reads_or_an_account_refused_stops_the_run() {
	assert!(matches!(said(&Engine::Gemini, &answered(json!({"markdown": 3}))), Err(Refused::Run(_))));
	let refused = json!({"status_code": 20000, "tasks_count": 1, "tasks": [{"status_code": 40200, "status_message": "Payment Required.", "result": null}]});
	assert!(matches!(said(&Engine::Gemini, &refused), Err(Refused::Run(_))));
}
