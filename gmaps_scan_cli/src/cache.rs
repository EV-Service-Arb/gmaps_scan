//! The billed answers, each kept beside the field mask and, for a lattice's search, the node it was
//! asked with: placement's own queries cache, one sqlite file (settings' `queries_cache`), keyed by the
//! request's URL and body.
use std::{
	path::Path,
	time::{Duration, SystemTime},
};

use eyre::{Result, WrapErr};
use gmaps_scan::{Answered, Held};
use gmaps_scan_core::{Ask, Node, PLACE, SEARCH_TEXT, grid::Bbox};
use rusqlite::{Connection, OptionalExtension};

/// `PRAGMA user_version` of the layout below; 0 is the one keyed by the body alone, every answer a search;
/// 1 the one that held a Maps pack under its provider's request, 2 under the ask it shared with keyword data.
const VERSION: i64 = 3;

pub struct Cache(Connection);
impl Cache {
	pub fn open(path: &Path) -> Result<Self> {
		if let Some(dir) = path.parent() {
			std::fs::create_dir_all(dir).wrap_err_with(|| format!("creating {}", dir.display()))?;
		}
		let mut db = Connection::open(path).wrap_err_with(|| format!("opening {}", path.display()))?;
		db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 10000;")?;
		let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
		let old: bool = db.query_row("SELECT count(*) > 0 FROM sqlite_schema WHERE name = 'answers'", [], |r| r.get(0))?;
		let tx = db.transaction()?;
		match (version, old) {
			(VERSION, _) => {}
			(0..=2, old) => {
				if version > 0 {
					rekey(&tx)?;
				} else {
					if old {
						tx.execute_batch("ALTER TABLE answers RENAME TO answers_by_body; DROP INDEX answers_at;")?;
					}
					tx.execute_batch(
						"CREATE TABLE answers (
						url TEXT NOT NULL,
						body TEXT NOT NULL,
						mask TEXT NOT NULL,
						answer TEXT NOT NULL CHECK (json_valid(answer)),
						fetched_us INTEGER NOT NULL,
						lat REAL,
						lng REAL,
						node TEXT CHECK (node IS NULL OR json_valid(node)),
						PRIMARY KEY (url, body)
					 ) STRICT;
					 CREATE INDEX answers_at ON answers (lat, lng);",
					)?;
					if old {
						tx.execute(
							"INSERT INTO answers SELECT ?1, body, mask, answer, fetched_us, lat, lng, node FROM answers_by_body",
							[SEARCH_TEXT],
						)?;
						tx.execute_batch("DROP TABLE answers_by_body;")?;
					}
				}
				tx.execute_batch(&format!("PRAGMA user_version = {VERSION};"))?;
			}
			(v, _) => eyre::bail!("{} is the queries cache's layout {v}, which this build does not know", path.display()),
		}
		tx.commit().wrap_err_with(|| format!("opening the queries cache at {}", path.display()))?;
		Ok(Self(db))
	}

	/// `answer` to `ask`, fetched at `at`. One asked again keeps the node it was first asked from.
	pub fn keep(&self, ask: &Ask, answer: &str, at: SystemTime) -> Result<()> {
		let us = i64::try_from(at.duration_since(SystemTime::UNIX_EPOCH).wrap_err("fetched before 1970")?.as_micros())?;
		let node = ask.node();
		self.0
			.execute(
				"INSERT INTO answers (url, body, mask, answer, fetched_us, lat, lng, node) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
				 ON CONFLICT (url, body) DO UPDATE SET answer = excluded.answer, fetched_us = excluded.fetched_us",
				(
					ask.url(),
					ask.body(),
					ask.mask(),
					answer,
					us,
					node.map(|n| n.at[0]),
					node.map(|n| n.at[1]),
					node.map(|n| serde_json::to_string(&n)).transpose()?,
				),
			)
			.wrap_err_with(|| format!("keeping the answer to {} {}", ask.url(), ask.body()))?;
		Ok(())
	}
}

/// Every pack held under a request it was once keyed by, kept under the ask it answers in its neutral form:
/// whoever answers it next, it is the same answer.
fn rekey(tx: &rusqlite::Transaction<'_>) -> Result<()> {
	let legacy: Vec<(String, String, String, i64)> = tx
		.prepare("SELECT url, body, answer, fetched_us FROM answers WHERE url != ?1 AND url NOT LIKE ?2 || '%'")?
		.query_map((SEARCH_TEXT, PLACE), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
		.collect::<rusqlite::Result<_>>()?;
	for (url, body, answer, us) in legacy {
		let (at, answer) = gmaps_scan_pack::rekeyed(&url, &body, &serde_json::from_str(&answer)?)
			.wrap_err_with(|| format!("rekeying {url} {body}"))?
			.ok_or_else(|| eyre::eyre!("{url} {body} is neither a Places request nor a pack's"))?;
		let ask = Ask::Pack(at);
		tx.execute("DELETE FROM answers WHERE url = ?1 AND body = ?2", (&url, &body))?;
		tx.execute(
			"INSERT INTO answers (url, body, mask, answer, fetched_us) VALUES (?1, ?2, '', ?3, ?4)",
			(ask.url(), ask.body(), answer.to_string(), us),
		)?;
	}
	Ok(())
}

impl Held for Cache {
	fn held(&self, ask: &Ask) -> Result<Option<(serde_json::Value, SystemTime)>> {
		let what = || format!("{} {}", ask.url(), ask.body());
		let row: Option<(String, i64, String)> = self
			.0
			.query_row("SELECT answer, fetched_us, mask FROM answers WHERE url = ?1 AND body = ?2", (ask.url(), ask.body()), |r| {
				Ok((r.get(0)?, r.get(1)?, r.get(2)?))
			})
			.optional()
			.wrap_err_with(|| format!("reading the answer to {}", what()))?;
		row.map(|(answer, us, mask)| {
			eyre::ensure!(mask == ask.mask(), "{} was answered for the mask {mask:?}, and is asked with {:?}", what(), ask.mask());
			let us = u64::try_from(us).wrap_err_with(|| format!("{} was fetched before 1970: {us} µs", what()))?;
			Ok((
				serde_json::from_str(&answer).wrap_err_with(|| format!("the answer kept for {} is not JSON", what()))?,
				SystemTime::UNIX_EPOCH + Duration::from_micros(us),
			))
		})
		.transpose()
	}

	fn every(&self) -> Result<Vec<Answered>> {
		let mut q = self.0.prepare_cached("SELECT url, body, answer, fetched_us FROM answers")?;
		let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?)))?;
		rows.map(|row| {
			let (url, body, answer, us) = row.wrap_err("reading the queries cache")?;
			let us = u64::try_from(us).wrap_err_with(|| format!("{url} {body} was fetched before 1970: {us} µs"))?;
			Ok(Answered {
				answer: serde_json::from_str(&answer).wrap_err_with(|| format!("the answer kept for {url} {body} is not JSON"))?,
				url,
				body,
				at: SystemTime::UNIX_EPOCH + Duration::from_micros(us),
			})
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

#[cfg(test)]
mod tests {
	use super::*;

	/// A search is read off the request it was asked with, as of its fetch; one never bought is none,
	/// and a search from no node is no lattice's.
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
		let ask = |q: &str, node: Option<Node>| Ask::Search {
			mask: String::new(),
			body: serde_json::json!({"textQuery": q}).to_string(),
			node,
		};
		let fetched = SystemTime::UNIX_EPOCH + Duration::from_micros(1_790_000_000_123_456);
		let cache = Cache::open(&path).unwrap();
		cache.keep(&ask("kept", Some(node)), r#"{"places":[]}"#, fetched).unwrap();
		cache.keep(&ask("scanned", None), r#"{"places":[]}"#, fetched).unwrap();
		let details = Ask::details("ChIJ");
		cache.keep(&details, r#"{"id":"ChIJ"}"#, fetched).unwrap();
		assert_eq!(cache.held(&ask("kept", Some(node))).unwrap(), Some((serde_json::json!({"places": []}), fetched)));
		assert_eq!(cache.held(&ask("missing", Some(node))).unwrap(), None);
		assert_eq!(cache.held(&details).unwrap(), Some((serde_json::json!({"id": "ChIJ"}), fetched)));
		assert_eq!(cache.nodes(node.tile).unwrap(), vec![node]);
		let narrower = Ask::Search {
			mask: "places.id".into(),
			body: serde_json::json!({"textQuery": "kept"}).to_string(),
			node: Some(node),
		};
		assert!(cache.held(&narrower).is_err(), "an answer for one mask is not one for another");
		drop(cache);
		for suffix in ["", "-wal", "-shm"] {
			match std::fs::remove_file(format!("{}{suffix}", path.display())) {
				Err(e) if e.kind() != std::io::ErrorKind::NotFound => panic!("removing the test's cache: {e}"),
				_ => {} // -wal and -shm go with the last writer
			}
		}
	}
}
