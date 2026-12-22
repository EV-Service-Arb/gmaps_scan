//! What buys what a study run in the GUI or a scan lacks, into the queries cache: listings and places of the
//! run's via among settings' `listing`, on settings' `places_keys` where that is Places; a Maps pack scan's
//! packs of settings' `pack`.
//!
//! ```text
//! run ─┬─ asks at its reach ─ what the study lacks next ─▶ gmaps_scan_listing, of the run's via ─▶ the cache
//!      └─ again, until none is lacking: whether a quadrant is behind one is known once it is answered
//! ```
use std::{
	collections::HashSet,
	path::PathBuf,
	sync::Mutex,
	time::{Duration, SystemTime},
};

use eyre::{Result, WrapErr, ensure, eyre};
use gmaps_scan::{
	pull::{Out, Pulled, Round, Shopper},
	scan,
};
use gmaps_scan_core::{
	Ask, Definition, Fields, Reach, Searches, Via,
	pull::Told,
	scan::{Read, Setup},
};
use gmaps_scan_listing::Listings;
use gmaps_scan_pack::Packs;
use gmaps_scan_web::{Again, Buyer, Order, Priced, Quote, Tried, Works};

use crate::{cache::Cache, keys::Keys};

pub struct Buys {
	/// `None`: the settings configure no one.
	pub listings: Option<Listings>,
	/// `None`: the settings configure no one.
	pub packs: Option<Packs>,
	pub keys: Keys,
	pub rt: tokio::runtime::Runtime,
	/// The queries cache.
	pub cache: PathBuf,
	/// Where a scan notes when it began, until one ends whole.
	pub resume: PathBuf,
	pub works: Works,
	/// One at a time: two would each buy what the other is buying.
	pub turn: Mutex<()>,
}

impl Buys {
	/// `ask` answered, a listing or a place by `via`, and kept, in a run that `began`; the USD it cost. A refusal
	/// is said as its sentence alone, and nothing of it is kept.
	fn buy(&self, cache: &Cache, ask: &Ask, via: Option<Via>, began: SystemTime) -> Result<f64> {
		let (answer, usd) = match ask {
			Ask::Pack(at) => {
				let packs = self.packs.as_ref().ok_or_else(|| eyre!("a Maps pack is answered through settings' `pack`, which is unset"))?;
				(serde_json::to_value(self.rt.block_on(packs.answer(at)).map_err(|r| eyre!("{r}"))?)?, 0.) // read off Maps in a browser, billed by no one
			}
			Ask::Keywords(_) | Ask::Answer(_) => unreachable!("the CLI asks no keyword data and no AI answer"),
			Ask::Listing { .. } | Ask::Place { .. } => {
				let listings = self.listings.as_ref().ok_or_else(|| eyre!("a listing is answered through settings' `listing`, which is unset"))?;
				let via = via.ok_or_else(|| eyre!("a listing or a place is bought of the via a run names, and this one names none"))?;
				let bought = match via {
					Via::Places => self.keys.answer(began, |key| self.rt.block_on(listings.answer(ask, via, Some(key))))?,
					Via::DataForSeo => self.rt.block_on(listings.answer(ask, via, None)).map_err(|r| eyre!("{r}"))?,
				};
				(bought.answer, bought.usd)
			}
		};
		cache.keep(ask, &answer, SystemTime::now())?;
		Ok(usd)
	}

	/// What a scan of §setup§ holds since its run began, having bought what it lacks of §via§ when §buy§;
	/// when not, what that is is said.
	pub fn scan(&self, setup: &Setup, buy: bool, via: Option<Via>) -> Result<Read> {
		let (id, began) = (setup.id(), SystemTime::now());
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
				let places = asks.iter().filter(|a| matches!(a, Ask::Place { .. })).count();
				eprintln!(
					"lacking: {} orderings this round (at most {} in all), {places} places; --buy buys them",
					asks.len() - places,
					setup.searches().at_most
				);
				break;
			}
			eprintln!("buying {} …", asks.len());
			for ask in &asks {
				// what was bought is answered, so asking it again would never end
				ensure!(bought.insert(ask.key().to_string()), "the scan asked again for {} once it was bought", ask.key());
				self.buy(&cache, ask, via, began)?;
			}
		}
		scan::read(setup, &(self.works)()?.since(since))
	}

	/// When the scan §id§ began: this one, or the last that did not end whole.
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

impl Buyer for Buys {
	fn vias(&self) -> Vec<Via> {
		self.listings.as_ref().map_or_else(Vec::new, Listings::vias)
	}

	fn quote(&self, def: &Definition, reach: Reach, again: Again) -> Result<Quote> {
		let searches = gmaps_scan::load(def)?.quote(&(self.works)()?.since(since(again)?), reach)?;
		Ok(Quote {
			searches,
			vias: self
				.vias()
				.into_iter()
				.map(|via| Priced {
					via,
					unit: gmaps_scan_listing::unit(via).to_owned(),
					units: gmaps_scan_listing::listing_most(reach.depth, Fields::Described, via)
						.map(|p| {
							let m = usize::try_from(p.units).expect("a listing's units fit");
							let units = Searches {
								first: searches.first * m,
								expected: searches.expected.map(|e| e * m as f64),
								at_most: searches.at_most * m,
							};
							(units, p.usd)
						})
						.map_err(|r| r.to_string()),
				})
				.collect(),
		})
	}

	fn places_keys(&self) -> Result<Vec<Tried>> {
		self.keys.tried()
	}

	fn run(&self, def: &Definition, Order { reach, again, via }: Order, told: &mut dyn FnMut(Told)) -> Result<()> {
		let _turn = self.turn.lock().map_err(|_| eyre!("an earlier run panicked: what it left half-bought is not known"))?;
		let since = since(again)?;
		let mut run = Run {
			buys: self,
			cache: Cache::open(&self.cache)?,
			via,
			began: SystemTime::now(),
			told,
		};
		let pulled = gmaps_scan::load(def)?.pull(|| Ok((self.works)()?.since(since)), reach, &mut run)?;
		assert_eq!(pulled, Pulled::Whole, "a run here is never broke");
		Ok(())
	}
}

/// A run of the GUI's, bought on the CLI's keys and accounts.
struct Run<'a> {
	buys: &'a Buys,
	cache: Cache,
	via: Via,
	began: SystemTime,
	told: &'a mut dyn FnMut(Told),
}
impl Shopper for Run<'_> {
	type Stop = eyre::Report;

	fn round(&mut self, _: &[Ask], _: Round, _: SystemTime) -> Result<()> {
		Ok(()) // no budget at this layer
	}

	fn buy(&mut self, ask: &Ask) -> Result<f64, Out<eyre::Report>> {
		self.buys.buy(&self.cache, ask, Some(self.via), self.began).map_err(Out::Stop)
	}

	fn told(&mut self, told: Told<'_>) {
		(self.told)(told);
	}
}

/// Of what is held, what `again` leaves fetched before it, as lacking.
fn since(again: Again) -> Result<Option<SystemTime>> {
	Ok(match again {
		Again::Older(d) => Some(SystemTime::now().checked_sub(d).ok_or_else(|| eyre!("{d:?} is before 1970"))?),
		Again::Nothing => None,
	})
}

#[cfg(test)]
mod tests {
	use std::{
		io::{BufRead, BufReader, Read, Write},
		net::TcpListener,
		sync::Arc,
	};

	use gmaps_scan_core::{Area, Country, Definition, Excluded, Gcid, Keyword, Sampling};
	use gmaps_scan_web::Outcome;

	use super::*;

	/// A stand-in at `http://127.0.0.1:<port>` answering every request `status` and `body`, for as long as
	/// the test runs.
	fn stub(status: u16, body: String) -> String {
		let listener = TcpListener::bind("127.0.0.1:0").unwrap();
		let origin = format!("http://{}", listener.local_addr().unwrap());
		std::thread::spawn(move || {
			for stream in listener.incoming() {
				let mut stream = stream.unwrap();
				let mut reader = BufReader::new(stream.try_clone().unwrap());
				let mut length = 0;
				//LOOP: a request's headers end at an empty line
				loop {
					let mut line = String::new();
					reader.read_line(&mut line).unwrap();
					if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
						length = n.trim().parse().unwrap();
					}
					if line == "\r\n" {
						break;
					}
				}
				reader.read_exact(&mut vec![0; length]).unwrap();
				write!(
					stream,
					"HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
					body.len()
				)
				.unwrap();
			}
		});
		origin
	}

	/// A Places quota refusal passes the run to the next key, and once every key is spent ends it on their
	/// sentences, which is what the map's notice says; the same study pulled over DataForSEO then completes
	/// and builds.
	#[test]
	fn a_spent_quota_is_said_and_another_via_answers() {
		let dir = std::env::temp_dir().join(format!("gmaps_scan_cli_via_{}", std::process::id()));
		gmaps_scan::testing::fixture(&dir).unwrap();
		let spent = r#"{"error":{"code":429,"message":"Quota exceeded","status":"RESOURCE_EXHAUSTED","details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"RATE_LIMIT_EXCEEDED","metadata":{"consumer":"projects/457304112528","quota_limit":"SearchTextRequestPerDayPerProject","window_start_time":"1796716800","quota_limit_value":"100"}}]}}"#;
		let at = gmaps_scan::testing::CENTER;
		let serp = serde_json::json!({"status_code": 20000, "cost": 0.002, "tasks": [{"status_code": 20000, "cost": 0.002, "result": [{"items_count": 1, "items": [{
			"type": "maps_search", "rank_group": 1, "place_id": "ChIJstub", "title": "Plomberie Stub", "latitude": at.lat, "longitude": at.lng,
			"rating": {"value": 4.5, "votes_count": 10}, "category": "Plombier", "category_ids": ["plumber"], "work_hours": {"current_status": "open"},
		}]}]}]});
		let listings = Listings::try_from(gmaps_scan_listing::Config {
			places: Some(gmaps_scan_listing::Places {
				origin: stub(429, spent.to_owned()),
			}),
			dataforseo: Some(gmaps_scan_dataforseo::DataForSeo {
				login: "login".into(),
				password: "password".into(),
				origin: stub(200, serp.to_string()),
			}),
		})
		.unwrap();
		let cache = dir.join("queries.db");
		let works: Works = {
			let (dir, cache) = (dir.clone(), cache.clone());
			Arc::new(move || Ok(gmaps_scan::Work::at(&dir, Box::new(Cache::open(&cache)?))))
		};
		let buys = Buys {
			listings: Some(listings),
			packs: None,
			keys: Keys {
				keys: ["a", "b"]
					.map(|n| crate::settings::PlacesKey {
						name: n.into(),
						key: format!("key-{n}"),
					})
					.into(),
				noted: dir.join("places_keys.json"),
			},
			rt: tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap(),
			cache,
			resume: dir.join("resume"),
			works: works.clone(),
			turn: Mutex::default(),
		};
		let def = Definition {
			area: Area::Point {
				slug: "clermont".into(),
				country: Country::FR,
				center: at,
				radius_m: gmaps_scan::testing::RADIUS_M,
				sampling: Sampling::Lattice,
			},
			category: Some(gmaps_scan_core::Category {
				trade: Gcid {
					id: "gcid:plumber".into(),
					name: "Plombier".into(),
				},
				country: "FR".into(),
				additional: Vec::new(),
				keywords: vec![Keyword {
					text: "plombier".into(),
					weight: Some(1.),
				}],
				excluded: Excluded::default(),
				demand: None,
			}),
		};
		let order = |via| Order {
			reach: Reach { depth: 60, precision: 0, cut: 0 },
			again: Again::Nothing,
			via,
		};
		let quote = buys.quote(&def, Reach { depth: 100, precision: 0, cut: 0 }, Again::Nothing).unwrap();
		let priced: Vec<(Via, bool)> = quote.vias.iter().map(|p| (p.via, p.units.is_ok())).collect();
		assert_eq!(priced, [(Via::Places, false), (Via::DataForSeo, true)], "Places reads no further than 60");

		let refused = buys.run(&def, order(Via::Places), &mut |_| {}).unwrap_err();
		let spent = "Google Places' quota is spent: this key's project is allowed 100 by SearchTextRequestPerDayPerProject, until 08:00 UTC. Raise it at https://console.cloud.google.com/apis/api/places.googleapis.com/quotas?project=457304112528";
		assert_eq!(format!("{refused:#}"), format!("every Places key is spent — a: {spent}; b: {spent}"));
		let tried: Vec<(String, Option<Outcome>)> = buys.places_keys().unwrap().into_iter().map(|t| (t.name, t.last.map(|l| l.1))).collect();
		let at_0 = Some(Outcome::Spent(spent.to_owned()));
		assert_eq!(tried, [("a".to_owned(), at_0.clone()), ("b".to_owned(), at_0)], "each key asked in turn, and noted");
		let mut billed = Vec::new();
		buys.run(&def, order(Via::DataForSeo), &mut |t| {
			if let Told::Answered(_, usd) = t {
				billed.push(usd);
			}
		})
		.unwrap();
		assert!(!billed.is_empty(), "each listing told as DataForSEO billed it: {billed:?}");
		assert!(billed.iter().all(|&u| u == 0.002), "each listing told as DataForSEO billed it: {billed:?}");
		let built = gmaps_scan::load(&def).unwrap().build(&works().unwrap()).unwrap();
		assert!(built.notice.is_none(), "{:?}", built.notice);
		let pois = built.trade.expect("DataForSEO's listings found a competitor").pois;
		assert_eq!(pois.iter().map(|p| p.poi.id.as_str()).collect::<Vec<_>>(), ["ChIJstub"]);
		std::fs::remove_dir_all(&dir).unwrap();
	}
}
