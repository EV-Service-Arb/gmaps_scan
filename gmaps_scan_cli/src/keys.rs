//! Settings' `places_keys`, asked in order: a key Google says is spent sits out until its window rolls
//! over, or, for billing, until the next run; each try's outcome is noted in a file, which is all that is
//! known of a key's quota — no API key can read what is left of it.
use std::{
	collections::BTreeMap,
	path::PathBuf,
	time::{SystemTime, UNIX_EPOCH},
};

use eyre::{Result, WrapErr, bail, eyre};
use gmaps_scan_listing::{Refused, Spent};
use gmaps_scan_web::{Outcome, Tried};
use serde::{Deserialize, Serialize};

use crate::settings::PlacesKey;

pub struct Keys {
	pub keys: Vec<PlacesKey>,
	/// What each key's last try came to, by its name.
	pub noted: PathBuf,
}

/// A key's last try.
#[derive(Deserialize, Serialize)]
struct Last {
	/// The key's last four: one renamed or replaced under its name was never tried.
	tail: String,
	/// Unix seconds.
	at: u64,
	came: Came,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Came {
	Answered,
	Spent(Spent),
	Refused(String),
}

impl Keys {
	/// What `ask` answers on the first key not sitting out since `began`, each spent one sat out after it is.
	pub fn answer<T>(&self, began: SystemTime, ask: impl Fn(&str) -> std::result::Result<T, Refused>) -> Result<T> {
		if self.keys.is_empty() {
			bail!("Google Places is asked on a key, and settings' `places_keys` names none");
		}
		let began = secs(began);
		let mut noted = self.read()?;
		for k in &self.keys {
			let tail = tail(&k.key);
			let out = |l: &Last| match &l.came {
				Came::Spent(Spent::Quota { reset, .. }) => secs(SystemTime::now()) < *reset,
				Came::Spent(Spent::Billing) => l.at >= began,
				Came::Answered | Came::Refused(_) => false,
			};
			if noted.get(&k.name).is_some_and(|l| l.tail == tail && out(l)) {
				continue;
			}
			let answered = ask(&k.key);
			let came = match &answered {
				Ok(_) => Came::Answered,
				Err(Refused::Key(s)) => Came::Spent(s.clone()),
				Err(Refused::Run(why)) => Came::Refused(why.clone()),
				Err(Refused::Ask(_)) => return answered.map_err(|r| eyre!("{r}")), // Google's failure, not the key's
			};
			noted.insert(
				k.name.clone(),
				Last {
					tail,
					at: secs(SystemTime::now()),
					came,
				},
			);
			self.write(&noted)?;
			match answered {
				Err(Refused::Key(_)) => {}
				a => return a.map_err(|r| eyre!("{r}")),
			}
		}
		let said: Vec<String> = self
			.keys
			.iter()
			.map(|k| match &noted[&k.name].came {
				Came::Spent(s) => format!("{}: {s}", k.name),
				Came::Answered | Came::Refused(_) => unreachable!("only a spent key is passed over"),
			})
			.collect();
		bail!("every Places key is spent — {}", said.join("; "))
	}

	pub fn tried(&self) -> Result<Vec<Tried>> {
		let noted = self.read()?;
		let now = secs(SystemTime::now());
		Ok(self
			.keys
			.iter()
			.map(|k| {
				let tail = tail(&k.key);
				let last = noted.get(&k.name).filter(|l| l.tail == tail).map(|l| {
					let came = match &l.came {
						Came::Answered => Outcome::Answered,
						Came::Spent(s) => Outcome::Spent(s.to_string()),
						Came::Refused(why) => Outcome::Refused(why.clone()),
					};
					(now.saturating_sub(l.at), came)
				});
				Tried { name: k.name.clone(), tail, last }
			})
			.collect())
	}

	fn read(&self) -> Result<BTreeMap<String, Last>> {
		match std::fs::read(&self.noted) {
			Ok(b) => serde_json::from_slice(&b).wrap_err_with(|| format!("{} is not what a key's tries are noted as", self.noted.display())),
			Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
			Err(e) => Err(e).wrap_err_with(|| format!("reading {}", self.noted.display())),
		}
	}

	/// Whole or not at all: the GUI reads it while a run writes it.
	fn write(&self, noted: &BTreeMap<String, Last>) -> Result<()> {
		let tmp = self.noted.with_extension("tmp");
		std::fs::write(&tmp, serde_json::to_vec_pretty(noted)?).wrap_err_with(|| format!("writing {}", tmp.display()))?;
		std::fs::rename(&tmp, &self.noted).wrap_err_with(|| format!("moving {} into place", tmp.display()))
	}
}

pub fn tail(key: &str) -> String {
	format!("…{}", &key[key.len().saturating_sub(4)..])
}

fn secs(t: SystemTime) -> u64 {
	t.duration_since(UNIX_EPOCH).expect("the clock is past 1970").as_secs()
}
