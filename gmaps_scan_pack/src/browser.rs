//! Maps itself, read in a headless Chromium of this crate's own (`browser_manipulation`: the patchright
//! driver, which leaves no automation mark on the page), one profile per device, through the configured
//! proxy. Nothing here touches a browser that runs anyone's Google accounts: Google flagging the
//! fingerprint or the address that reads Maps must cost nothing else.
//!
//! ```text
//! one ask at a time, PAUSE apart ─ the device's browser (launched once) ─ a tab ─▶ maps/search/<term>/@lat,lng,<z>z?hl=
//!   consent.google.com ─ "Reject all" (kept in the profile), else Run
//!   /sorry/             ─ Run: Google flagged the address
//!   Maps' own /search?…tbm=map answer ─ 20 places ─▶ the same request at offset 20, 40, … in the page ─▶ to the depth
//! ```
//! Headless Chromium is served Maps' "limited view": it lists every place, which is all that is read.
use std::time::{Duration, Instant};

use browser_manipulation::{Launch, ProxySettings, Robot, Viewport};
use futures_util::StreamExt;
use gmaps_scan_core::{
	Kind, Place, Profile,
	ask::Refused,
	pack::{Pack, PackAt},
	scan::Device,
};
use serde_json::Value;

/// Between two asks, at least, plus up to as much again.
const PAUSE: Duration = Duration::from_secs(2);
/// For any one page of Maps to answer.
const WAIT: Duration = Duration::from_secs(30);
/// What Maps lists a page.
const PAGE: usize = 20;
/// The answer Maps' page fetches its list from: `/search?…tbm=map…`, its parameters in either device's order.
const LIST: &str = "tbm=map";
/// "Reject all" on the consent page: the reject form carries `set_eom=true` whatever the language. The page
/// holds each form twice, one of them hidden: the first visible is pressed.
const CONSENT_REJECT: &[&str] = &[
	r#"form[action*="consent.google.com/save"]:has(input[name="set_eom"][value="true"]) button >> visible=true >> nth=0"#,
	r#"button[aria-label*="Reject all" i] >> visible=true >> nth=0"#,
	r#"button[aria-label*="Tout refuser" i] >> visible=true >> nth=0"#,
	r#"button[aria-label*="Alle ablehnen" i] >> visible=true >> nth=0"#,
];
const FETCH: &str = "async (u) => { const r = await fetch(u, { credentials: 'include' }); return [r.status, await r.text()]; }";

pub(crate) struct Browser {
	config: crate::Browser,
	proxy: Option<ProxySettings>,
	open: tokio::sync::Mutex<Open>,
}
impl Browser {
	pub(crate) async fn pack(
		&self,
		PackAt {
			term,
			at,
			zoom,
			device,
			language,
			depth,
		}: &PackAt,
	) -> Result<Pack, Refused> {
		let mut open = self.open.lock().await;
		if let Some(last) = open.last {
			let jitter = Duration::from_millis(u64::from(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("after 1970").subsec_millis()) * 2);
			tokio::time::sleep((PAUSE + jitter).saturating_sub(last.elapsed())).await;
		}
		let browser = match device {
			Device::Desktop => &mut open.desktop,
			Device::Mobile => &mut open.mobile,
		};
		if browser.is_none() {
			*browser = Some(self.launch(*device).await?);
		}
		let browser = browser.as_ref().expect("launched above");
		let read = read(browser, &maps_url(term, *at, *zoom, language), usize::from(*depth)).await;
		open.last = Some(Instant::now());
		read
	}

	async fn launch(&self, device: Device) -> Result<browser_manipulation::Browser<Robot>, Refused> {
		let failed = |e: String| Refused::Run(format!("the browser that reads Maps: {e}"));
		let (name, viewport, user_agent) = match device {
			Device::Desktop => (
				"desktop",
				Viewport {
					width: 1366,
					height: 768,
					device_scale_factor: 1.,
				},
				None,
			),
			Device::Mobile => (
				"mobile",
				Viewport {
					width: 412,
					height: 915,
					device_scale_factor: 2.625,
				},
				Some(self.mobile_ua().await.map_err(failed)?),
			),
		};
		let launch = Launch::Owned {
			profile: self.config.profile.join(name),
			executable: self.config.chromium.clone(),
			headless: true,
			viewport: Some(viewport),
			args: vec![],
			proxy: self.proxy.clone(),
			user_agent,
		};
		browser_manipulation::Browser::launch(launch, Robot, None).await.map_err(|e| failed(format!("{e}")))
	}

	/// A phone's Chrome of the executable's version: Maps serves its phone layout by the agent alone.
	async fn mobile_ua(&self) -> Result<String, String> {
		let out = tokio::process::Command::new(&self.config.chromium)
			.arg("--version")
			.output()
			.await
			.map_err(|e| format!("{} --version: {e}", self.config.chromium.display()))?;
		let said = String::from_utf8_lossy(&out.stdout);
		let major = said
			.split_whitespace()
			.find_map(|w| w.split('.').next().filter(|m| m.len() >= 2 && m.bytes().all(|b| b.is_ascii_digit())))
			.ok_or_else(|| format!("{} --version says no version: {said}", self.config.chromium.display()))?;
		Ok(format!(
			"Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Mobile Safari/537.36"
		))
	}
}

#[derive(Default)]
struct Open {
	desktop: Option<browser_manipulation::Browser<Robot>>,
	mobile: Option<browser_manipulation::Browser<Robot>>,
	last: Option<Instant>,
}

impl TryFrom<crate::Browser> for Browser {
	type Error = eyre::Report;

	fn try_from(config: crate::Browser) -> eyre::Result<Self> {
		eyre::ensure!(config.chromium.is_file(), "the browser's Chromium {} is no file", config.chromium.display());
		let proxy = match &config.proxy {
			crate::Proxy::Direct => None,
			crate::Proxy::Via(raw) => {
				let u = url::Url::parse(raw).map_err(|e| eyre::eyre!("the browser's proxy is not a URL: {e}"))?;
				let host = u.host_str().ok_or_else(|| eyre::eyre!("the browser's proxy names no host"))?;
				let server = match u.port() {
					Some(p) => format!("{}://{host}:{p}", u.scheme()),
					None => format!("{}://{host}", u.scheme()),
				};
				let p = ProxySettings::new(server);
				Some(match (u.username(), u.password()) {
					("", None) => p,
					(user, Some(pass)) if !user.is_empty() => p.username(user).password(pass),
					_ => eyre::bail!("the browser's proxy has a user without a password, or a password without a user"),
				})
			}
		};
		Ok(Self {
			config,
			proxy,
			open: tokio::sync::Mutex::default(),
		})
	}
}

fn maps_url(term: &str, at: [f64; 2], zoom: u8, language: &str) -> String {
	let mut u = url::Url::parse("https://www.google.com/maps/search/").expect("a URL");
	u.path_segments_mut().expect("a base").pop_if_empty().push(term).push(&format!("@{},{},{zoom}z", at[0], at[1]));
	u.query_pairs_mut().append_pair("hl", language);
	u.into()
}

async fn read(browser: &browser_manipulation::Browser<Robot>, url: &str, depth: usize) -> Result<Pack, Refused> {
	let ask = |e: browser_manipulation::Error| Refused::Ask(format!("Maps did not answer: {e}"));
	let mut tab = browser.tab().await.map_err(|e| Refused::Run(format!("the browser that reads Maps: {e}")))?;
	tab.set_timeout(WAIT).await;
	let mut lists = std::pin::pin!(tab.responses(LIST).await.map_err(ask)?);
	tab.goto(url).await.map_err(ask)?;
	if wall(&tab.url())? {
		let found = tab
			.wait_for_any(CONSENT_REJECT)
			.await
			.map_err(|e| Refused::Run(format!("Google's consent page could not be answered: no \"Reject all\" to press ({e})")))?;
		tab.click(CONSENT_REJECT[found])
			.await
			.map_err(|e| Refused::Run(format!("Google's consent page could not be answered: {e}")))?;
		tab.wait_for_url("**/maps/**")
			.await
			.map_err(|e| Refused::Run(format!("Google's consent page did not let Maps through: {e}")))?;
		if wall(&tab.url())? {
			return Err(Refused::Run("Google's consent page came back once answered".to_owned()));
		}
	}
	let first = tokio::time::timeout(WAIT, lists.next())
		.await
		.map_err(|_| Refused::Ask(format!("Maps listed nothing in {WAIT:?}")))?
		.ok_or_else(|| Refused::Ask("Maps' page closed before it listed".to_owned()))?
		.map_err(ask)?;
	let mut places = Vec::new();
	let mut page = listed(first.status, &String::from_utf8_lossy(&first.body))?;
	let mut offset = 0;
	//LOOP: each page is the next 20 of Maps' list, to the depth or its end
	loop {
		let full = page.len() == PAGE;
		for p in page {
			if !places.iter().any(|q: &Place| q.id == p.id) {
				places.push(p);
			}
		}
		offset += PAGE;
		if places.len() >= depth || !full {
			break;
		}
		let next = at_offset(&first.url, offset)?;
		let (status, body): (u16, String) = tab.eval(FETCH, &next).await.map_err(ask)?;
		page = listed(status, &body)?;
	}
	if let Err(e) = tab.close().await {
		return Err(Refused::Run(format!("the browser that reads Maps could not close a tab: {e}")));
	}
	places.truncate(depth);
	Ok(Pack { places })
}

/// Whether a landing at `url` is Google's consent page, which is answered; its unusual-traffic page
/// refuses the run.
pub(crate) fn wall(url: &str) -> Result<bool, Refused> {
	if url.contains("/sorry/") {
		Err(Refused::Run(format!("Google flagged the address Maps is read from (its unusual-traffic page, {url})")))
	} else {
		Ok(url.contains("consent.google.com"))
	}
}

/// Maps' list request `first` at `offset`: its `pb` keeps every field but the page's size (7) and offset
/// (8), which follow the viewport's (4).
pub(crate) fn at_offset(first: &str, offset: usize) -> Result<String, Refused> {
	let changed = |why: &str| Refused::Run(format!("Maps' list request no longer reads ({why}): {first}"));
	let mut u = url::Url::parse(first).map_err(|_| changed("not a URL"))?;
	let pairs: Vec<(String, String)> = u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
	let pb = pairs.iter().find(|(k, _)| k == "pb").map(|(_, v)| v).ok_or_else(|| changed("no pb"))?;
	let tokens: Vec<&str> = pb.split('!').skip(1).collect();
	let mut fields: Vec<&[&str]> = Vec::new();
	let mut i = 0;
	while i < tokens.len() {
		// a message `<n>m<k>` is followed by its k descendants
		let k = match tokens[i]
			.split_once('m')
			.filter(|(n, _)| n.bytes().all(|b| b.is_ascii_digit()))
			.and_then(|(_, k)| k.parse::<usize>().ok())
		{
			Some(k) => k,
			None => 0, // a field, not a message
		};
		let end = (i + 1 + k).min(tokens.len());
		fields.push(&tokens[i..end]);
		i = end;
	}
	let is = |f: &&[&str], n: &str| f[0].strip_prefix(n).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_alphabetic()));
	let at = fields.iter().position(|f| is(f, "4")).ok_or_else(|| changed("no viewport"))? + 1;
	let (size, off) = (format!("7i{PAGE}"), format!("8i{offset}"));
	let mut out: Vec<&str> = Vec::new();
	for (j, f) in fields.iter().enumerate() {
		if j == at {
			out.extend([size.as_str(), off.as_str()]);
		}
		if !is(f, "7") && !is(f, "8") {
			out.extend(f.iter());
		}
	}
	if at == fields.len() {
		out.extend([size.as_str(), off.as_str()]);
	}
	let pb = format!("!{}", out.join("!"));
	u.query_pairs_mut()
		.clear()
		.extend_pairs(pairs.iter().map(|(k, v)| (k.as_str(), if k == "pb" { pb.as_str() } else { v.as_str() })));
	Ok(u.into())
}

/// The places one of Maps' list answers holds, in its order: `[64][i][1]` as a desktop is answered,
/// `[0][1][i][14]` as a phone is. Places' id at `[78]`, else `cid:` and the CID, the second half of `[10]`.
pub(crate) fn listed(status: u16, body: &str) -> Result<Vec<Place>, Refused> {
	if status != 200 {
		return Err(Refused::Ask(format!("Maps' list answered {status}")));
	}
	let unreadable = |why: &str| Refused::Ask(format!("Maps' list does not read ({why}): {}", body.chars().take(200).collect::<String>()));
	let json = match body.strip_prefix(")]}'") {
		Some(j) => j.to_owned(),
		None => {
			let (wrapped, _) = body.split_once("/*\"\"*/").ok_or_else(|| unreadable("neither form Maps answers in"))?;
			let w: Value = serde_json::from_str(wrapped).map_err(|_| unreadable("its wrapper is not JSON"))?;
			w["d"]
				.as_str()
				.and_then(|d| d.strip_prefix(")]}'"))
				.ok_or_else(|| unreadable("its wrapper holds no list"))?
				.to_owned()
		}
	};
	let d: Value = serde_json::from_str(&json).map_err(|_| unreadable("not JSON"))?;
	let entries: Vec<&Value> = match (&d[64], &d[0][1]) {
		(Value::Array(l), _) => l.iter().map(|e| &e[1]).filter(|p| p.is_array()).collect(), // a slot that is no place (an ad's) holds none
		(Value::Null, Value::Array(l)) => l.iter().map(|e| &e[14]).filter(|p| p.is_array()).collect(), // its first entry is the query's
		_ => return Err(unreadable("no list where Maps keeps it")),
	};
	entries
		.into_iter()
		.map(|p| place(p).map_err(|why| Refused::Run(format!("a place Maps lists no longer reads ({why}): {p}"))))
		.collect()
}

fn place(p: &Value) -> Result<Place, &'static str> {
	let id = match (p[78].as_str(), p[10].as_str()) {
		(Some(id), _) => id.to_owned(),
		(None, Some(fid)) => {
			let hex = fid.rsplit_once(":0x").ok_or("its feature id is not two halves")?.1;
			format!("cid:{}", u64::from_str_radix(hex, 16).map_err(|_| "its CID is not hex")?)
		}
		(None, None) => return Err("it names no place"),
	};
	Ok(Place {
		name: p[11].as_str().ok_or("no name")?.to_owned(),
		at: [p[9][2].as_f64().ok_or("no latitude")?, p[9][3].as_f64().ok_or("no longitude")?],
		rating: p[4][7].as_f64(),
		reviews: match &p[4][8] {
			Value::Null => 0, // Maps gives no count where nobody reviewed it
			n => n.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or("its review count is not one")?,
		},
		kind: p[13][0].as_str().map(|label| Kind::Category { id: None, label: label.to_owned() }),
		address: None,
		website: None,
		phone: None,
		status: None,
		profile: Profile::default(),
		id,
	})
}
