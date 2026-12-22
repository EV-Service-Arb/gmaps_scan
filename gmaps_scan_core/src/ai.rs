//! An AI engine's answer to a searcher's prompt, and who it names. Who answers is the host's choice, made where
//! it attaches `gmaps_scan_ai`; an answer is keyed by its [`Ask`] and held as [`Said`].
//!
//! Who an answer names, in order ([`Said::order`]), is read off its text, its sources and the businesses the
//! engine itself names (ChatGPT's alone):
//!
//! ```text
//! tracked     its name in the text word for word, case, accents, punctuation, "and" and a legal form aside;
//!             or a URL of its site (the host less www., under the site's path) or carrying its place id
//!             a name made of the prompt's words alone is matched by its site alone
//! untracked   a business the engine names that no tracked one is: `named:<its name>`
//! order       where the folded text first names it; one named by a source alone, after, in the sources' order
//! ```
//!
//! Read so, a namesake elsewhere is named as the tracked one, as is a name inside a longer one and a mention
//! warning against it; a site on a shared host (a social page) matches every page under its path. A name
//! written otherwise (abbreviated, translated) is missed, and an untracked business no engine names is in
//! no order: on an engine that names none, the order is among the tracked alone.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Dropped from a business's name before it is looked for: a name is written without them as often as with.
const LEGAL_FORMS: &[&str] = &[
	"sarl", "sas", "sasu", "eurl", "sa", "sci", "snc", "gmbh", "ug", "ag", "kg", "bv", "nv", "srl", "spa", "sl", "llc", "inc", "ltd", "limited", "plc", "corp", "co",
];

const AND: &[&str] = &["and", "et", "und", "y", "e"];

/// An engine, and where it takes its searcher to be.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[schemars(rename = "AnswerEngine")]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Engine {
	/// ChatGPT searching the web, of a country (ISO 3166-1 alpha-2): it takes no point.
	ChatGpt { country: String },
	/// Gemini, of a searcher at a point.
	Gemini,
	/// Perplexity's sonar searching the web, of a country (ISO 3166-1 alpha-2).
	Perplexity { country: String },
	/// Google's AI Mode, on mobile, of a searcher at a point.
	AiMode,
	/// The AI Overview over Google's results, on mobile, of a searcher at a point; none shown names no one.
	AiOverview,
}
impl Engine {
	/// It takes a searcher's point, else a country alone.
	pub fn at_point(&self) -> bool {
		matches!(self, Self::Gemini | Self::AiMode | Self::AiOverview)
	}
}

/// Everything an answer depends on, and nothing about who answers it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[schemars(rename = "AnswerAsk")]
#[serde(deny_unknown_fields)]
pub struct Ask {
	pub engine: Engine,
	/// As a searcher types it.
	pub prompt: String,
	/// ISO 639-1, as the prompt is written.
	pub language: String,
	/// [lat, lon] of the searcher, exactly where [`Engine::at_point`].
	pub at: Option<[f64; 2]>,
}

/// An answer, as the engine gave it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Said {
	/// Markdown.
	pub text: String,
	/// The businesses the engine itself names, in its order.
	pub named: Vec<Named>,
	/// Every source it gives, in its order, each once.
	pub cited: Vec<String>,
}
impl Said {
	/// Who it names, by id, in the order it names them (the module's doc), `tracked` taken as asked of `prompt`.
	pub fn order(&self, prompt: &str, tracked: &[Tracked]) -> Vec<String> {
		let text = format!(" {} ", fold(&self.text));
		let prompt: Vec<String> = fold(prompt).split(' ').map(str::to_owned).collect();
		let after = |url: &str| self.cited.iter().position(|c| c == url).map(|i| text.len() + i);
		let mut found: Vec<(usize, String)> = Vec::new();
		for t in tracked {
			let name = words(&t.name);
			let by_name = (!name.is_empty() && !name.iter().all(|w| prompt.contains(w)))
				.then(|| text.find(&format!(" {} ", name.join(" "))))
				.flatten();
			let mine = |url: &str| t.mine(url);
			let by_site = t.site.as_deref().and_then(|s| text.find(&format!(" {} ", fold(&bare(s)))));
			let by_source = self
				.cited
				.iter()
				.chain(self.named.iter().flat_map(|n| &n.urls))
				.filter(|u| mine(u))
				.filter_map(|u| after(u))
				.min();
			let by_entity = self
				.named
				.iter()
				.filter(|n| n.urls.iter().any(|u| mine(u)))
				.filter_map(|n| text.find(&format!(" {} ", words(&n.name).join(" "))))
				.min();
			if let Some(at) = [by_name, by_site, by_source, by_entity].into_iter().flatten().min() {
				found.push((at, t.id.clone()));
			}
		}
		for (i, n) in self.named.iter().enumerate() {
			let name = words(&n.name);
			let is_tracked = tracked.iter().any(|t| words(&t.name) == name || n.urls.iter().any(|u| t.mine(u)));
			if !is_tracked && !name.is_empty() {
				let at = text.find(&format!(" {} ", name.join(" "))).unwrap_or(text.len() + self.cited.len() + i);
				found.push((at, format!("named:{}", n.name.trim())));
			}
		}
		found.sort();
		let mut seen = std::collections::HashSet::new();
		found.into_iter().map(|(_, id)| id).filter(|id| seen.insert(id.clone())).collect()
	}
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Named {
	pub name: String,
	pub urls: Vec<String>,
}

/// A business an answer is read for.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Tracked {
	/// Places' id.
	pub id: String,
	pub name: String,
	/// Its website, where it has one.
	pub site: Option<String>,
}

impl Tracked {
	/// `url` is a page of its site, or carries its place id.
	pub fn mine(&self, url: &str) -> bool {
		self.site.as_deref().is_some_and(|s| at_site(url, s)) || url.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).any(|w| w == self.id)
	}
}

/// `url`'s host, less `www.`.
pub fn host(url: &str) -> String {
	bare(url).split('/').next().expect("split yields one at least").to_owned()
}

/// Lowercased, accents, punctuation and "and" dropped (an `&` is written out as often), words single-spaced.
fn fold(s: &str) -> String {
	s.nfkd()
		.filter(|c| !is_combining_mark(*c))
		.flat_map(char::to_lowercase)
		.map(|c| if c.is_alphanumeric() { c } else { ' ' })
		.collect::<String>()
		.split_whitespace()
		.filter(|w| !AND.contains(w))
		.collect::<Vec<_>>()
		.join(" ")
}

/// A business's name as looked for: folded, its legal form dropped.
fn words(name: &str) -> Vec<String> {
	fold(name).split(' ').filter(|w| !w.is_empty() && !LEGAL_FORMS.contains(w)).map(str::to_owned).collect()
}

/// A URL less its scheme, `www.`, query and fragment, its host lowercased.
fn bare(url: &str) -> String {
	let url = url.trim();
	let rest = url.split_once("://").map_or(url, |(_, r)| r);
	let rest = rest.split(['?', '#']).next().expect("split yields one at least");
	let (host, path) = rest.split_once('/').map_or((rest, ""), |(h, p)| (h, p));
	let host = host.to_lowercase();
	let host = host.strip_prefix("www.").unwrap_or(&host);
	match path.trim_end_matches('/') {
		"" => host.to_owned(),
		path => format!("{host}/{path}"),
	}
}

/// `url` is a page of `site`: its host, under its path.
fn at_site(url: &str, site: &str) -> bool {
	let (url, site) = (bare(url), bare(site));
	url == site || url.starts_with(&format!("{site}/"))
}
