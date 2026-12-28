//! The billed answers, each under its ask's key and beside, for a lattice's listing, the node it was asked
//! from: placement's own queries cache, one sqlite file (settings' `queries_cache`).
use std::{
	io::BufRead,
	path::Path,
	time::{Duration, SystemTime},
};

use eyre::{Result, WrapErr};
use gmaps_scan::{Answered, Held};
use gmaps_scan_core::{Ask, Key, Listed, Node, Place, grid::Bbox, pack::Pack};
use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;

/// `PRAGMA user_version` of the layout below. [`LATEST_ALONE`] is brought to it as it is opened; those before
/// held answers under a request's URL and body, which `tmp/rekey_queries_cache.rs` rekeys once.
const VERSION: i64 = 5;
/// The layout that kept an answer's latest version alone.
const LATEST_ALONE: i64 = 4;
/// Every version of every answer: one asked again is a row beside the last.
const LAYOUT: &str = "CREATE TABLE answers (
		key TEXT NOT NULL,
		fetched_us INTEGER NOT NULL,
		answer TEXT NOT NULL CHECK (json_valid(answer)),
		lat REAL,
		lng REAL,
		node TEXT CHECK (node IS NULL OR json_valid(node)),
		PRIMARY KEY (key, fetched_us)
	 ) STRICT;
	 CREATE INDEX answers_at ON answers (lat, lng);";

pub struct Cache(Connection);
impl Cache {
	pub fn open(path: &Path) -> Result<Self> {
		if let Some(dir) = path.parent() {
			std::fs::create_dir_all(dir).wrap_err_with(|| format!("creating {}", dir.display()))?;
		}
		let mut db = Connection::open(path).wrap_err_with(|| format!("opening {}", path.display()))?;
		db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 10000;")?;
		let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
		let held: bool = db.query_row("SELECT count(*) > 0 FROM sqlite_schema WHERE name = 'answers'", [], |r| r.get(0))?;
		match (version, held) {
			(VERSION, _) => {}
			(0, false) => {
				let tx = db.transaction()?;
				tx.execute_batch(&format!("{LAYOUT} PRAGMA user_version = {VERSION};"))?;
				tx.commit().wrap_err_with(|| format!("creating the queries cache at {}", path.display()))?;
			}
			(LATEST_ALONE, true) => {
				let tx = db.transaction()?;
				tx.execute_batch(&format!(
					"ALTER TABLE answers RENAME TO latest;
					 DROP INDEX answers_at;
					 {LAYOUT}
					 INSERT INTO answers (key, fetched_us, answer, lat, lng, node) SELECT key, fetched_us, answer, lat, lng, node FROM latest;
					 DROP TABLE latest;
					 PRAGMA user_version = {VERSION};"
				))?;
				tx.commit().wrap_err_with(|| format!("bringing the queries cache at {} to layout {VERSION}", path.display()))?;
			}
			(v, _) => eyre::bail!(
				"{} is the queries cache's layout {v}, which this build reads only once `tmp/rekey_queries_cache.rs` rekeyed it",
				path.display()
			),
		}
		Ok(Self(db))
	}

	/// `answer` to `ask`, fetched at `at`, beside every version its key holds.
	pub fn keep(&self, ask: &Ask, answer: &serde_json::Value, at: SystemTime) -> Result<()> {
		let us = i64::try_from(at.duration_since(SystemTime::UNIX_EPOCH).wrap_err("fetched before 1970")?.as_micros())?;
		let key = ask.key();
		eyre::ensure!(self.version(&key, answer, us, ask.node())?, "{key} is held already as of {us} µs");
		Ok(())
	}

	/// Each version of `lines` (JSON lines of `{key, answer, fetched_us, node}`) this lacks, kept as of its own
	/// fetch, all or none: how many, of how many.
	pub fn take(&mut self, lines: impl BufRead) -> Result<(usize, usize)> {
		let tx = self.0.unchecked_transaction()?;
		let (mut kept, mut of) = (0, 0);
		for (n, line) in lines.lines().enumerate() {
			let l: Line = serde_json::from_str(&line?).wrap_err_with(|| format!("line {} is no version of an answer", n + 1))?;
			match &l.key {
				Key::Listing(_) => drop(Listed::deserialize(&l.answer).wrap_err_with(|| format!("line {}: {} answered with no listing", n + 1, l.key))?),
				Key::Place { .. } => drop(Place::deserialize(&l.answer).wrap_err_with(|| format!("line {}: {} answered with no place", n + 1, l.key))?),
				Key::Pack(_) => drop(Pack::deserialize(&l.answer).wrap_err_with(|| format!("line {}: {} answered with no pack", n + 1, l.key))?),
				Key::Keywords(_) | Key::Answer(_) => eyre::bail!("line {}: {} is nothing this tool asks", n + 1, l.key),
			}
			kept += usize::from(self.version(&l.key, &l.answer, l.fetched_us, l.node)?);
			of += 1;
		}
		tx.commit()?;
		Ok((kept, of))
	}

	/// Whether it was not held yet.
	fn version(&self, key: &Key, answer: &serde_json::Value, us: i64, node: Option<Node>) -> Result<bool> {
		let kept = self
			.0
			.execute(
				"INSERT INTO answers (key, fetched_us, answer, lat, lng, node) VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT DO NOTHING",
				(
					key.to_string(),
					us,
					answer.to_string(),
					node.map(|n| n.at[0]),
					node.map(|n| n.at[1]),
					node.map(|n| serde_json::to_string(&n)).transpose()?,
				),
			)
			.wrap_err_with(|| format!("keeping the answer to {key}"))?;
		Ok(kept == 1)
	}
}

/// One version of an answer, as a cache hands it to another: a line of JSON.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
	key: Key,
	answer: serde_json::Value,
	fetched_us: i64,
	/// The lattice node it was asked from; null where none was.
	node: Option<Node>,
}

impl Held for Cache {
	fn held(&self, key: &Key) -> Result<Option<(serde_json::Value, SystemTime)>> {
		let row: Option<(String, i64)> = self
			.0
			.query_row("SELECT answer, fetched_us FROM answers WHERE key = ?1 ORDER BY fetched_us DESC LIMIT 1", [key.to_string()], |r| {
				Ok((r.get(0)?, r.get(1)?))
			})
			.optional()
			.wrap_err_with(|| format!("reading the answer to {key}"))?;
		row.map(|(answer, us)| answered(key, &answer, us)).transpose()
	}

	fn every(&self) -> Result<Vec<Answered>> {
		let mut q = self.0.prepare_cached("SELECT key, answer, fetched_us FROM answers")?;
		let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))?;
		rows.map(|row| {
			let (key, answer, us) = row.wrap_err("reading the queries cache")?;
			let key: Key = key.parse().wrap_err_with(|| format!("{key} is no ask's key"))?;
			let (answer, at) = answered(&key, &answer, us)?;
			Ok(Answered { key, answer, at })
		})
		.collect()
	}

	fn nodes(&self, within: Bbox) -> Result<Vec<Node>> {
		let mut q = self
			.0
			.prepare_cached("SELECT DISTINCT node FROM answers WHERE node IS NOT NULL AND lat BETWEEN ?1 AND ?2 AND lng BETWEEN ?3 AND ?4")?;
		let rows = q.query_map((within.lat[0], within.lat[1], within.lon[0], within.lon[1]), |r| r.get::<_, String>(0))?;
		rows.map(|n| {
			let n = n.wrap_err("reading the nodes of the queries cache")?;
			serde_json::from_str(&n).wrap_err_with(|| format!("a node kept is not one: {n}"))
		})
		.collect()
	}
}

fn answered(key: &Key, answer: &str, us: i64) -> Result<(serde_json::Value, SystemTime)> {
	let us = u64::try_from(us).wrap_err_with(|| format!("{key} was fetched before 1970: {us} µs"))?;
	Ok((
		serde_json::from_str(answer).wrap_err_with(|| format!("the answer kept for {key} is not JSON"))?,
		SystemTime::UNIX_EPOCH + Duration::from_micros(us),
	))
}

#[cfg(test)]
mod tests {
	use gmaps_scan_core::{Around, Fields, Listing};

	use super::*;

	/// A listing is read off what it is held under, as of its fetch; one never bought is none, and one
	/// asked from no node is no lattice's.
	#[test]
	fn the_cache_serves_what_it_holds_as_of_its_fetch() {
		let path = std::env::temp_dir().join(format!("gmaps_queries_cache_{}.db", std::process::id()));
		let node = Node {
			at: [45.78, 3.07],
			tile: Bbox {
				lat: [45.777, 45.783],
				lon: [3.066, 3.074],
			},
			step_m: 600.,
			raw_m: 612.5,
		};
		let ask = |q: &str, node: Option<Node>| Ask::Listing {
			listing: Listing {
				term: q.to_owned(),
				around: Around::Tile(node.map_or(Bbox { lat: [0., 1.], lon: [0., 1.] }, |n| n.tile)),
				language: "fr".into(),
			},
			depth: 20,
			fields: Fields::Ids,
			node,
		};
		let fetched = SystemTime::UNIX_EPOCH + Duration::from_micros(1_790_000_000_123_456);
		let cache = Cache::open(&path).unwrap();
		let listed = serde_json::json!({"places": [], "depth": 20, "more": false});
		cache.keep(&ask("kept", Some(node)), &listed, fetched).unwrap();
		cache.keep(&ask("scanned", None), &listed, fetched).unwrap();
		assert_eq!(cache.held(&ask("kept", Some(node)).key()).unwrap(), Some((listed.clone(), fetched)));
		assert_eq!(cache.held(&ask("missing", Some(node)).key()).unwrap(), None);
		assert_eq!(cache.nodes(node.tile).unwrap(), vec![node]);
		assert_eq!(cache.every().unwrap().len(), 2);

		let again = serde_json::json!({"places": [{"id": "a"}], "depth": 20, "more": false});
		let later = fetched + Duration::from_secs(60);
		cache.keep(&ask("kept", Some(node)), &again, later).unwrap();
		assert_eq!(cache.held(&ask("kept", Some(node)).key()).unwrap(), Some((again.clone(), later)), "the latest serves");
		assert_eq!(cache.every().unwrap().len(), 3, "and the one before it stays");

		// as a cache was laid out while it kept the latest alone
		cache
			.0
			.execute_batch(
				"DROP INDEX answers_at; ALTER TABLE answers RENAME TO v5;
				 CREATE TABLE answers (key TEXT PRIMARY KEY, answer TEXT NOT NULL, fetched_us INTEGER NOT NULL, lat REAL, lng REAL, node TEXT) STRICT;
				 INSERT INTO answers SELECT key, answer, max(fetched_us), lat, lng, node FROM v5 GROUP BY key; DROP TABLE v5;
				 CREATE INDEX answers_at ON answers (lat, lng); PRAGMA user_version = 4;",
			)
			.unwrap();
		drop(cache);
		let mut cache = Cache::open(&path).unwrap();
		assert_eq!(cache.held(&ask("kept", Some(node)).key()).unwrap(), Some((again.clone(), later)));
		assert_eq!(cache.nodes(node.tile).unwrap(), vec![node]);

		let line = serde_json::json!({"key": ask("kept", None).key(), "answer": listed, "fetched_us": 1_790_000_000_123_456_i64, "node": null}).to_string();
		let told = format!("{line}\n{line}\n");
		assert_eq!(cache.take(told.as_bytes()).unwrap(), (1, 2), "a version held is not taken twice");
		assert_eq!(cache.every().unwrap().len(), 3);
		assert!(cache.take(&b"{}"[..]).is_err());
		drop(cache);
		for suffix in ["", "-wal", "-shm"] {
			match std::fs::remove_file(format!("{}{suffix}", path.display())) {
				Err(e) if e.kind() != std::io::ErrorKind::NotFound => panic!("removing the test's cache: {e}"),
				_ => {} // -wal and -shm go with the last writer
			}
		}
	}
}
