//! Google Places, which buys what a study run in the GUI or a scan lacks, at settings' `places_key`,
//! into the queries cache.
//!
//! ```text
//! run ─┬─ asks at its reach ─ what the study lacks next ─▶ POST places:searchText ─▶ the cache
//!      └─ again, until none is lacking: whether a page or a quadrant is behind one is known once it is answered
//! ```
use std::{
	collections::HashSet,
	path::PathBuf,
	sync::Mutex,
	time::{Duration, SystemTime},
};

use eyre::{Result, WrapErr, bail, ensure, eyre};
use gmaps_scan::scan;
use gmaps_scan_core::{
	Ask, Definition, MAPS_SERP, Reach,
	scan::{Read, Setup},
};
use gmaps_scan_sources::work::Kind;
use gmaps_scan_web::{Again, Buyer, Order, Quote, Told, Works};

use crate::cache::Cache;

pub struct Places {
	/// `None`: the settings name none.
	pub key: Option<String>,
	/// DataForSEO's "login:password"; `None`: the settings name none.
	pub dataforseo: Option<String>,
	/// The queries cache.
	pub cache: PathBuf,
	/// Where a pull that asks everything again notes when it began, until one ends whole.
	pub resume: PathBuf,
	pub works: Works,
	/// One at a time: two would each buy what the other is buying.
	pub turn: Mutex<()>,
}

impl Places {
	/// An answer that is a refusal is an error, and never kept: it would answer for its request.
	fn fetch(&self, ask: &Ask) -> Result<String> {
		if let Ask::Serp { body } = ask {
			return self.serp(body);
		}
		let key = self
			.key
			.as_deref()
			.ok_or_else(|| eyre!("what is asked is bought of Google Places, and settings carry no `places_key`"))?;
		#[cfg(debug_assertions)]
		let url = match std::env::var("GOP_PLACES_STUB") {
			Ok(origin) => ask.url().replace("https://places.googleapis.com", &origin),
			Err(_) => ask.url(), // unset: Google itself
		};
		#[cfg(not(debug_assertions))]
		let url = ask.url();
		let what = format!("{url} {}", ask.body());
		let agent: ureq::Agent = ureq::Agent::config_builder()
			.http_status_as_error(false)
			.timeout_global(Some(Duration::from_secs(30)))
			.build()
			.into();
		let mut res = match ask {
			Ask::Search { body, .. } => agent
				.post(&url)
				.header("content-type", "application/json")
				.header("x-goog-api-key", key)
				.header("x-goog-fieldmask", ask.mask())
				.send(body),
			Ask::Details { .. } => agent.get(&url).header("x-goog-api-key", key).header("x-goog-fieldmask", ask.mask()).call(),
			Ask::Serp { .. } => unreachable!("asked of DataForSEO above"),
		}
		.wrap_err_with(|| what.clone())?;
		let text = res.body_mut().read_to_string().wrap_err_with(|| format!("reading Places' answer to {what}"))?;
		if res.status() == 429 {
			bail!(spent(&text).ok_or_else(|| eyre!("Places refused {what}: 429 {text}"))?);
		}
		ensure!(res.status().is_success(), "Places refused {what}: {} {text}", res.status());
		let json: serde_json::Value = serde_json::from_str(&text).wrap_err_with(|| format!("Places answered {what} with non-JSON: {text}"))?;
		if let Some(e) = json.get("error") {
			bail!("Places refused {what}: {e}");
		}
		Ok(text)
	}

	/// A Maps SERP of DataForSEO's; a refusal, of the request or of its one task, is an error.
	fn serp(&self, body: &str) -> Result<String> {
		let login = self
			.dataforseo
			.as_deref()
			.ok_or_else(|| eyre!("a Maps pack scan is bought of DataForSEO, and settings carry no `dataforseo`"))?;
		#[cfg(debug_assertions)]
		let url = match std::env::var("GOP_SERP_STUB") {
			Ok(origin) => MAPS_SERP.replace("https://api.dataforseo.com", &origin),
			Err(_) => MAPS_SERP.to_owned(), // unset: DataForSEO itself
		};
		#[cfg(not(debug_assertions))]
		let url = MAPS_SERP.to_owned();
		let agent: ureq::Agent = ureq::Agent::config_builder()
			.http_status_as_error(false)
			.timeout_global(Some(Duration::from_secs(120)))
			.build()
			.into();
		let mut res = agent
			.post(&url)
			.header("content-type", "application/json")
			.header("authorization", &format!("Basic {}", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, login)))
			.send(body)
			.wrap_err_with(|| format!("{url} {body}"))?;
		let text = res.body_mut().read_to_string().wrap_err_with(|| format!("reading DataForSEO's answer to {body}"))?;
		ensure!(res.status().is_success(), "DataForSEO refused {body}: {} {text}", res.status());
		let json: serde_json::Value = serde_json::from_str(&text).wrap_err_with(|| format!("DataForSEO answered {body} with non-JSON: {text}"))?;
		ensure!(
			json["tasks"].as_array().is_some_and(|t| !t.is_empty()),
			"DataForSEO answered {body} with no task, billing nothing: asked again on the next run"
		);
		for v in [&json, &json["tasks"][0]] {
			ensure!(v["status_code"] == 20000, "DataForSEO refused {body}: {} {}", v["status_code"], v["status_message"]);
		}
		Ok(text)
	}

	/// What a scan of §setup§ holds since its run began, having bought what it lacks when §buy§; when not,
	/// what that is is said.
	pub fn scan(&self, setup: &Setup, buy: bool) -> Result<Read> {
		let id = setup.id();
		let since = Some(self.began(&id)?);
		let cache = Cache::open(&self.cache)?;
		let mut bought = HashSet::new();
		//LOOP: a repeated ask errors, so it ends once the scan asks for nothing
		loop {
			let asks: Vec<Ask> = scan::asks(setup, &(self.works)()?.since(since))?.into_iter().map(|l| l.ask).collect();
			if asks.is_empty() {
				let at = self.resume.join(&id);
				std::fs::remove_file(&at).wrap_err_with(|| format!("removing {}", at.display()))?;
				break;
			}
			if !buy {
				let details = asks.iter().filter(|a| matches!(a, Ask::Details { .. })).count();
				eprintln!(
					"lacking: {} searches or SERPs this round (at most {} in all), {details} places' details; --buy buys them",
					asks.len() - details,
					setup.searches().at_most
				);
				break;
			}
			eprintln!("buying {} …", asks.len());
			for ask in &asks {
				// what was bought is answered, so asking it again would never end
				ensure!(
					bought.insert((ask.url(), ask.body().to_owned())),
					"the scan asked again for {} {} once it was bought",
					ask.url(),
					ask.body()
				);
				let answer = self.fetch(ask).wrap_err("what the scan bought is kept, and a scan again buys the rest")?;
				cache.keep(ask, &answer, SystemTime::now())?;
			}
		}
		scan::read(setup, &(self.works)()?.since(since))
	}

	/// When the run that asks everything of §id§ again began: this one, or the last that did not end whole.
	fn began(&self, id: &str) -> Result<SystemTime> {
		let at = self.resume.join(id);
		match std::fs::read_to_string(&at) {
			Ok(s) => Ok(SystemTime::UNIX_EPOCH + Duration::from_secs(s.trim().parse().wrap_err_with(|| format!("{} is not seconds: {s:?}", at.display()))?)),
			Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
				let now = SystemTime::now();
				std::fs::create_dir_all(&self.resume).wrap_err_with(|| format!("creating {}", self.resume.display()))?;
				std::fs::write(&at, now.duration_since(SystemTime::UNIX_EPOCH)?.as_secs().to_string()).wrap_err_with(|| format!("writing {}", at.display()))?;
				Ok(now)
			}
			Err(e) => Err(e).wrap_err_with(|| format!("reading {}", at.display())),
		}
	}
}

impl Buyer for Places {
	fn quote(&self, def: &Definition, reach: Reach) -> Result<Quote> {
		let study = gmaps_scan::load(def)?;
		let held = (self.works)()?;
		study.quote(&held, reach)?; // for the ages of what is held, which a quote since now serves none of
		Ok(Quote {
			searches: study.quote(&(self.works)()?.since(Some(SystemTime::now())), reach)?,
			oldest_days: held.age(Kind::Inventory).map(|a| a.oldest.as_secs_f64() / 86_400.),
		})
	}

	fn run(&self, def: &Definition, Order { reach, again }: Order, told: &mut dyn FnMut(Told)) -> Result<()> {
		let _turn = self.turn.lock().map_err(|_| eyre!("an earlier run panicked: what it left half-bought is not known"))?;
		let since = match again {
			Again::Every => Some(self.began(&def.id())?),
			Again::Older(d) => Some(SystemTime::now().checked_sub(d).ok_or_else(|| eyre!("{d:?} is before 1970"))?),
			Again::Nothing => None,
		};
		let study = gmaps_scan::load(def)?;
		let cache = Cache::open(&self.cache)?;
		let mut bought = HashSet::new();
		//LOOP: a repeated ask errors, so it ends once placement asks for nothing
		loop {
			let asks = study.asks(&(self.works)()?.since(since), reach)?;
			if asks.is_empty() {
				if again == Again::Every {
					let at = self.resume.join(def.id());
					std::fs::remove_file(&at).wrap_err_with(|| format!("removing {}", at.display()))?;
				}
				return Ok(());
			}
			told(Told::Round {
				nodes: asks.iter().map(|a| a.node().expect("a study's search is asked from a node").at).collect(),
			});
			for ask in &asks {
				// what was bought is answered, so asking it again would never end
				ensure!(bought.insert(ask.body().to_owned()), "placement asked again for {} once it was bought", ask.body());
				let answer = self
					.fetch(ask)
					.wrap_err_with(|| format!("buying {}: what it bought is kept, and a run again buys the rest", def.name()))?;
				cache.keep(ask, &answer, SystemTime::now())?;
				told(Told::Answered {
					node: ask.node().expect("a study's search is asked from a node").at,
				});
			}
		}
	}
}

/// Google's quota refusal, said as what was spent and where it is raised; `None`: not one.
fn spent(text: &str) -> Option<String> {
	let json: serde_json::Value = serde_json::from_str(text).ok()?; // not JSON: no quota of Google's to name, and the raw refusal is said
	let m = json["error"]["details"]
		.as_array()?
		.iter()
		.find(|d| d["@type"] == "type.googleapis.com/google.rpc.ErrorInfo")?
		.get("metadata")?;
	let (limit, value, project) = (m["quota_limit"].as_str()?, m["quota_limit_value"].as_str()?, m["consumer"].as_str()?.strip_prefix("projects/")?);
	let reset = if limit.contains("PerDay") { ", which resets at midnight Pacific time" } else { "" };
	Some(format!(
		"Google Places' quota is spent: this key's project is allowed {value} by {limit}{reset}. Raise it at https://console.cloud.google.com/apis/api/places.googleapis.com/quotas?project={project}"
	))
}

#[cfg(test)]
mod tests {
	#[test]
	fn a_spent_daily_quota_is_said_plainly() {
		let body = r#"{"error":{"code":429,"message":"Quota exceeded for quota metric 'SearchTextRequest' and limit 'SearchTextRequest per day' of service 'places.googleapis.com' for consumer 'project_number:457304112528'.","status":"RESOURCE_EXHAUSTED","details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"RATE_LIMIT_EXCEEDED","domain":"googleapis.com","metadata":{"consumer":"projects/457304112528","quota_limit":"SearchTextRequestPerDayPerProject","window_start_time":"1796716800","quota_unit":"1/d/{project}","quota_metric":"places.googleapis.com/SearchTextRequest","service":"places.googleapis.com","quota_limit_value":"3","quota_location":"global"}},{"@type":"type.googleapis.com/google.rpc.Help","links":[{"description":"Request a higher quota limit.","url":"https://cloud.google.com/docs/quotas/help/request_increase"}]}]}}"#;
		insta::assert_snapshot!(super::spent(body).unwrap(), @"Google Places' quota is spent: this key's project is allowed 3 by SearchTextRequestPerDayPerProject, which resets at midnight Pacific time. Raise it at https://console.cloud.google.com/apis/api/places.googleapis.com/quotas?project=457304112528");
	}
}
