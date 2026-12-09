//! A study run: for the first time, or again over answers that aged. Who buys it is the CLI's to say;
//! here is what it says before, the confirming, and the panel's pull of the study shown.
use std::time::Duration;

use ev_lib::uikit_leptos::{AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle};
use gmaps_scan_core::{DEPTH_STEP, MAX_DEPTH, MAX_PRECISION, Reach, Searches, Via, grid::Bbox};
use leptos::prelude::*;
use serde::{Deserialize, Serialize};

use crate::map::State;

const HOUR: u64 = 3_600;
const DAY: u64 = 24 * HOUR;
/// The slider's, each about twice the one before it: as typed, and its seconds.
const STOPS: [(&str, u64); 15] = [
	("1h", HOUR),
	("2h", 2 * HOUR),
	("4h", 4 * HOUR),
	("8h", 8 * HOUR),
	("16h", 16 * HOUR),
	("1d", DAY),
	("2d", 2 * DAY),
	("4d", 4 * DAY),
	("1w", 7 * DAY),
	("2w", 14 * DAY),
	("1M", 30 * DAY),
	("2M", 60 * DAY),
	("4M", 120 * DAY),
	("8M", 240 * DAY),
	("1y", 365 * DAY),
];

/// Whoever buys the listings a study lacks.
#[cfg(feature = "ssr")]
pub trait Buyer: Send + Sync {
	/// Who may answer a run here.
	fn vias(&self) -> Vec<Via>;
	fn quote(&self, def: &gmaps_scan_core::Definition, reach: Reach, again: Again) -> eyre::Result<Quote>;
	/// What `def` lacks at `order`'s reach, bought of its via, and its `again` of what is held; what came of
	/// it is held once this returns. `told` hears it as it goes. A refusal's error is its sentence alone:
	/// it is what the map's notice says.
	fn run(&self, def: &gmaps_scan_core::Definition, order: Order, told: &mut dyn FnMut(Told)) -> eyre::Result<()>;
	/// Each Places key a run may be billed on, in the order they are asked.
	fn places_keys(&self) -> eyre::Result<Vec<Tried>>;
}

/// A Places key, as its last try left it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Tried {
	pub name: String,
	/// Its last four.
	pub tail: String,
	/// Seconds ago, and what came of it; `None`: never tried.
	pub last: Option<(u64, Outcome)>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
	Answered,
	/// At 0 for a window, as Google's sentence says.
	Spent(String),
	/// Refused for anything but its quota.
	Refused(String),
}

/// What a buyer tells of a pull under way, each listing by the tile of the node it is asked from
/// (`Ask::node`).
#[cfg(feature = "ssr")]
#[derive(Debug)]
pub enum Told {
	/// A round of what the study lacks.
	Round { tiles: Vec<Bbox> },
	/// One listing of it answered, and the USD it cost.
	Answered { tile: Bbox, usd: f64 },
}

/// Which of the answers held of a study a run asks again.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Again {
	/// Every one at least this old.
	Older(Duration),
	Nothing,
}

/// A run: how far it reaches, which of what is held it asks again, and who answers it.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Order {
	pub reach: Reach,
	pub again: Again,
	pub via: Via,
}

/// What a run buys.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Quote {
	pub searches: Searches,
	/// What it comes to of each who may answer it.
	pub vias: Vec<Priced>,
}

/// A run's listings in one via's units, or why that via cannot answer them.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Priced {
	pub via: Via,
	/// What one unit is, plural: `Places requests`.
	pub unit: String,
	/// In its units, and the most one listing comes to in USD.
	pub units: Result<(Searches, f64), String>,
}

/// Each Places key a run may be billed on, in the order they are asked, as of when the panel opened.
#[component]
pub fn PlacesKeys(state: State) -> impl IntoView {
	let read = LocalResource::new(crate::map::places_keys);
	let rows = move || -> Result<Vec<Tried>, String> { read.get().ok_or_else(|| "reading …".to_owned())? };
	view! {
		<div id="placesKeys" class="panel">
			<h4>"Google Places keys"</h4>
			{move || match rows() {
				Err(e) => view! { <div class="note">{e}</div> }.into_any(),
				Ok(rows) if rows.is_empty() => {
					view! { <div class="note">"settings' places_keys names none"</div> }.into_any()
				}
				Ok(rows) => {
					rows
						.into_iter()
						.map(|Tried { name, tail, last }| {
							let (said, why, spent) = match last {
								None => ("never tried".to_owned(), None, false),
								Some((ago, Outcome::Answered)) => {
									(format!("answered · {}", since(ago)), None, false)
								}
								Some((ago, Outcome::Spent(why))) => {
									(format!("at 0 · {}", since(ago)), Some(why), true)
								}
								Some((ago, Outcome::Refused(why))) => {
									(format!("refused · {}", since(ago)), Some(why), true)
								}
							};
							view! {
								<div class="row">
									<span>{format!("{name} {tail}")}</span>
									<span class:spent=spent>{said}</span>
								</div>
								{why.map(|w| view! { <div class="note">{w}</div> })}
							}
						})
						.collect_view()
						.into_any()
				}
			}}
			<div class="note">
				"What a key has left is known only from its last try: Google tells no key its quota until it refuses."
			</div>
			<button on:click=move |_| state.places_keys.set(false)>"Close"</button>
		</div>
	}
}

/// `text` as a `v_utils::Timeframe`, which the page does not link.
#[server]
pub async fn timeframe(text: String) -> Result<Duration, ServerFnError> {
	let t: v_utils::Timeframe = text.parse().map_err(|e| ServerFnError::new(format!("{e}")))?;
	match t.duration() {
		Duration::ZERO => Err(ServerFnError::new("no time at all")),
		d => Ok(d),
	}
}

#[component]
pub fn Confirm(state: State, at: (Option<String>, String), again: Again, quote: Quote) -> impl IntoView {
	let Quote { searches, vias } = quote;
	let title = StoredValue::new(match &at.0 {
		Some(c) => format!("Pull {c} in {}?", at.1),
		None => format!("Pull {}?", at.1),
	});
	let what = StoredValue::new(match again {
		Again::Nothing => format!("What it lacks: {}.", searched(searches)),
		Again::Older(_) => format!("What it lacks, and what of it is older than {}: {}.", state.older.get_untracked(), searched(searches)),
	});
	let at = StoredValue::new(at);
	let vias = StoredValue::new(vias);
	let buyable = move || state.via.get().is_some_and(|v| vias.with_value(|ps| ps.iter().any(|p| p.via == v && p.units.is_ok())));
	view! {
		<div id="confirm">
			<AlertDialog
				open=true
				on_open_change=Callback::new(move |open: bool| {
					if !open {
						state.confirm.set(None);
					}
				})
			>
				<AlertDialogContent
					class="text-ink"
					aria_labelledby="confirm-title"
					aria_describedby="confirm-what"
				>
					<AlertDialogHeader>
						<AlertDialogTitle id="confirm-title">{title.get_value()}</AlertDialogTitle>
						<AlertDialogDescription id="confirm-what">{what.get_value()}</AlertDialogDescription>
					</AlertDialogHeader>
					<fieldset class="vias">
						<legend>"Who answers it"</legend>
						{vias
							.get_value()
							.into_iter()
							.map(|p| {
								let (via, ok) = (p.via, p.units.is_ok());
								view! {
									<label class:refused=!ok>
										<input
											type="radio"
											name="via"
											prop:disabled=!ok
											prop:checked=move || state.via.get() == Some(via)
											on:change=move |_| state.via.set(Some(via))
										/>
										{format!("{via}: {}", priced(&p, searches))}
									</label>
								}
							})
							.collect_view()}
					</fieldset>
					<AlertDialogFooter>
						<AlertDialogCancel>"Cancel"</AlertDialogCancel>
						{move || {
							buyable()
								.then(|| {
									view! {
										<AlertDialogAction on_click=Callback::new(move |_| crate::map::run(
											state,
											at.get_value(),
											again,
										))>"Buy"</AlertDialogAction>
									}
								})
						}}
					</AlertDialogFooter>
				</AlertDialogContent>
			</AlertDialog>
		</div>
	}
}

/// How far a run reaches: places per listing, the lattice's step and the demand it cuts below; and
/// who answers it. Fixed while a run is under way, whose lattice is drawn.
#[component]
pub fn Reaching(state: State) -> impl IntoView {
	let reach = move || state.reach.get().expect("set at boot, before any study is open");
	let set = move |f: &dyn Fn(&mut Reach)| state.reach.update(|r| f(r.as_mut().expect("set at boot, before any study is open")));
	view! {
		<div class="row reach">
			<label title="who answers the run's listings: each bills in its own units">
				"via"
				<select on:change=move |ev| {
					let v = event_target_value(&ev);
					state.via.set(v.parse().ok());
				}>
					<option value="" prop:selected=move || state.via.get().is_none()>
						"who answers"
					</option>
					{move || {
						state
							.vias
							.get()
							.into_iter()
							.map(|v| {
								let name: &'static str = v.into();
								view! {
									<option value=name prop:selected=move || state.via.get() == Some(v)>
										{v.to_string()}
									</option>
								}
							})
							.collect_view()
					}}
				</select>
			</label>
			<label title="places down each listing: each is billed by its depth, whatever it holds; past what a tile lists, a finer step finds more">
				"depth"
				<select
					prop:disabled=move || state.running.get()
					on:change=move |ev| {
						let v = event_target_value(&ev);
						set(&|r| r.depth = v.parse().expect("an option's value is its number"));
					}
				>
					{(DEPTH_STEP..=MAX_DEPTH)
						.step_by(usize::from(DEPTH_STEP))
						.map(|d| {
							view! {
								<option value=d prop:selected=move || reach().depth == d>
									{d}
								</option>
							}
						})
						.collect_view()}
				</select>
			</label>
			<label title="the lattice's step, halved or doubled: finer asks again only where a search was cut short">
				"step"
				<select
					prop:disabled=move || state.running.get()
					on:change=move |ev| {
						let v = event_target_value(&ev).parse().expect("an option's value is its number");
						set(&|r| r.precision = v);
					}
				>
					{(-MAX_PRECISION..=MAX_PRECISION)
						.rev()
						.map(|p| {
							let label = match p {
								0 => "×1".to_owned(),
								p if p > 0 => format!("÷{}", 1 << p),
								p => format!("×{}", 1 << -p),
							};
							view! {
								<option value=p prop:selected=move || reach().precision == p>
									{label}
								</option>
							}
						})
						.collect_view()}
				</select>
			</label>
			<label title="a tile holding under this share of the mean demand of the others is not asked, and the rest are read again until none is">
				"cut"
				<select
					prop:disabled=move || state.running.get()
					on:change=move |ev| {
						let v = event_target_value(&ev).parse().expect("an option's value is its number");
						set(&|r| r.cut = v);
					}
				>
					{move || {
						let at = reach().cut;
						let mut stops: Vec<u8> = (0..=50).step_by(5).collect();
						if !stops.contains(&at) {
							stops.push(at);
							stops.sort_unstable();
						}
						stops
							.into_iter()
							.map(|c| {
								view! {
									<option value=c prop:selected=move || reach().cut == c>
										{format!("{c} %")}
									</option>
								}
							})
							.collect_view()
					}}
				</select>
			</label>
		</div>
	}
}

/// What the study shown lacks, pulled; what of it is old, refreshed.
#[component]
pub fn Pull(state: State) -> impl IntoView {
	let read = LocalResource::new(move || {
		let text = state.older.get();
		async move { (text.clone(), timeframe(text).await.map_err(|e| e.to_string())) }
	});
	// of the text as it stands, never of one it replaced
	let older = Memo::new(move |_| read.get().filter(|(of, _)| state.older.with(|t| t == of)).map(|(_, d)| d));
	let old = move || older.get().and_then(Result::ok); // the input says what is wrong
	Effect::new(move |_| state.older_s.set(old().map(|d| d.as_secs())));
	let spendable = move || !state.running.get() && state.via.get().is_some();
	// which button the run under way shows on
	let pressed = RwSignal::new(None::<&'static str>);
	let pull = move |again, button| {
		pressed.set(Some(button));
		let at = crate::map::at(state).expect("shown under a study");
		crate::map::quote(state, at, again)
	};
	let progress = move || {
		let at = crate::map::at(state);
		match state.pulling.get().filter(|(of, _)| Some(of) == at.as_ref()) {
			Some((_, p)) => {
				let (done, asked) = p.sum();
				view! {
					{format!("{done}/{asked} listings")}
					<span class="cost">{p.said()}</span>
				}
				.into_any()
			}
			None => "Pulling …".into_any(),
		}
	};
	move || {
		let held = state.summary.get()?.trade.is_some();
		crate::map::at(state)?.0?; // the grid alone is nobody's to buy
		// of the tiles a pull at the reach starts from: its cut leaves some of the study's out
		let lacking = state.model.with_value(|m| {
			let p = &m.as_ref()?.payload;
			p.notice.as_ref()?.missing?;
			let reach = state.reach.get().expect("set at boot, before any study is open");
			let n: usize = p
				.sampling
				.roots(reach)
				.iter()
				.map(|r| r.held.as_ref().expect("a study lacking searches has a category"))
				.map(|h| h.asks - h.held)
				.sum();
			(n > 0).then_some(n)
		});
		let busy = move |button| state.running.get() && pressed.get() == Some(button);
		Some(view! {
			<div id="pull">
				<Reaching state />
				{lacking
					.map(|n| {
						view! {
							<button
								class="pull"
								class:busy=move || busy("pull")
								aria-busy=move || busy("pull").to_string()
								prop:disabled=move || !spendable()
								on:click=move |_| pull(Again::Nothing, "pull")
							>
								{move || busy("pull").then(|| view! { <span class="spin"></span> })}
								{move || match busy("pull") {
									true => progress(),
									false => format!("Pull data ({n}+ listings)").into_any(),
								}}
							</button>
						}
					})}
				{held
					.then(|| {
						view! {
							<div class="row older">
								<label for="older">"Refresh older than"</label>
								<input
									type="text"
									id="older"
									title="as 12h, 3d, 2w, 6M, 1y"
									aria-invalid=move || older.with(|o| matches!(o, Some(Err(_)))).to_string()
									prop:value=move || state.older.get()
									on:input=move |ev| state.older.set(event_target_value(&ev))
								/>
							</div>
							<input
								type="range"
								aria-label="how far back is old"
								aria-valuetext=move || state.older.get()
								min="0"
								max=STOPS.len() - 1
								prop:value=move || {
									old()
										.map(|d| {
											STOPS
												.partition_point(|(_, s)| *s < d.as_secs())
												.min(STOPS.len() - 1)
												.to_string()
										})
								}
								on:input=move |ev| {
									let stop: usize = event_target_value(&ev)
										.parse()
										.expect("a range's value is one of its steps");
									state.older.set(STOPS[stop].0.to_owned());
								}
							/>
							<button
								class="refresh"
								class:busy=move || busy("refresh")
								aria-busy=move || busy("refresh").to_string()
								prop:disabled=move || !spendable() || old().is_none()
								on:click=move |_| pull(
									Again::Older(old().expect("disabled without one")),
									"refresh",
								)
							>
								{move || busy("refresh").then(|| view! { <span class="spin"></span> })}
								{move || match (busy("refresh"), lacking) {
									(true, _) => progress(),
									(false, Some(n)) => format!("Refresh data, and pull the {n}+ lacking").into_any(),
									(false, None) => "Refresh data".into_any(),
								}}
							</button>
							{move || {
								older.get().and_then(Result::err).map(|e| view! { <div class="note">{e}</div> })
							}}
						}
					})}
				<div class="note" title="the keys this page and a run are billed on, by their last four">
					{move || {
						state
							.on_file
							.get()
							.iter()
							.map(|(n, k)| format!("{n} {k}"))
							.collect::<Vec<_>>()
							.join(" · ")
					}}
				</div>
				{move || {
					(!state.certain.get())
						.then(|| {
							view! {
								<div class="note">
									"Each pull is priced and confirmed first: served without --spend-real-quota-i-am-human."
								</div>
							}
						})
				}}
			</div>
		})
	}
}

fn since(secs: u64) -> String {
	match secs {
		s if s < 60 => "just now".to_owned(),
		s if s < HOUR => format!("{} min ago", s.div_euclid(60)),
		s if s < DAY => format!("{} h ago", s.div_euclid(HOUR)),
		s => format!("{} d ago", s.div_euclid(DAY)),
	}
}

/// Of a quote: what is expected, up to the most it can come to.
fn searched(s: Searches) -> String {
	match s.expected {
		Some(e) => format!("≈{e:.0} listings, up to {}", s.at_most),
		None => format!("{} listings, and whatever is behind them, up to {}", s.first, s.at_most),
	}
}

/// Of a quote of `searches`, in one via's units and in USD, at most what each listing can come to.
fn priced(p: &Priced, searches: Searches) -> String {
	match &p.units {
		Err(why) => why.clone(),
		Ok((s, usd)) => match (s.expected, searches.expected) {
			(Some(e), Some(l)) => format!("≈{e:.0} {} ≈ {}, up to {} = {}", p.unit, dollars(l * usd), s.at_most, dollars(searches.at_most as f64 * usd)),
			_ => format!(
				"{} {} = {}, and whatever is behind them, up to {} = {}",
				s.first,
				p.unit,
				dollars(searches.first as f64 * usd),
				s.at_most,
				dollars(searches.at_most as f64 * usd)
			),
		},
	}
}

fn dollars(usd: f64) -> String {
	match usd {
		u if u < 1. => format!("${u:.3}"),
		u => format!("${u:.2}"),
	}
}

/// A pull so far.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct Progress {
	/// Each tile asked of, and of its searches how many are asked and how many answered.
	pub tiles: Vec<(Bbox, u32, u32)>,
	/// USD spent.
	pub usd: f64,
	/// Listings the pull's quote expects in all; `None`: it knows only its first round.
	pub expected: Option<f64>,
	/// The most a listing comes to in USD: what one is reckoned at until one is answered.
	pub listing_usd: f64,
	/// Seconds it had run when last told.
	pub secs: f64,
}
impl Progress {
	#[cfg(feature = "ssr")]
	pub(crate) fn try_new(quote: Quote, via: gmaps_scan_core::Via) -> eyre::Result<Self> {
		let p = quote.vias.into_iter().find(|p| p.via == via).ok_or_else(|| eyre::eyre!("{via} answers no pull here"))?;
		let (_, listing_usd) = p.units.map_err(|why| eyre::eyre!(why))?;
		Ok(Self {
			tiles: Vec::new(),
			usd: 0.,
			expected: quote.searches.expected,
			listing_usd,
			secs: 0.,
		})
	}

	#[cfg(feature = "ssr")]
	pub(crate) fn hear(&mut self, told: Told, secs: f64) {
		self.secs = secs;
		match told {
			Told::Round { tiles } =>
				for at in tiles {
					match self.tiles.iter_mut().find(|n| n.0 == at) {
						Some(n) => n.1 += 1,
						None => self.tiles.push((at, 1, 0)),
					}
				},
			Told::Answered { tile, usd } => {
				let n = self.tiles.iter_mut().find(|n| n.0 == tile).expect("a search answered is of a round told");
				n.2 += 1;
				assert!(n.2 <= n.1, "{tile:?} answered more searches than it was asked");
				self.usd += usd;
			}
		}
	}

	/// Searches answered, asked.
	fn sum(&self) -> (u32, u32) {
		self.tiles.iter().fold((0, 0), |(d, a), n| (d + n.2, a + n.1))
	}

	/// Spent, and what is left of what the quote expects, in USD and in time, each at the pace so far.
	fn said(&self) -> String {
		let (done, asked) = self.sum();
		let left = self.expected.map_or(f64::from(asked), |e| e.max(f64::from(asked))) - f64::from(done);
		let spent = format!("{} spent", dollars(self.usd));
		match done {
			0 => format!("{spent} · ≈{} to go", dollars(left * self.listing_usd)),
			d => {
				let d = f64::from(d);
				format!("{spent} · ≈{}, {} to go", dollars(left * self.usd / d), took(left * self.secs / d))
			}
		}
	}
}

fn took(secs: f64) -> String {
	match secs {
		s if s < 90. => format!("{s:.0} s"),
		s if s < 90. * 60. => format!("{:.0} min", s / 60.),
		s => format!("{:.1} h", s / 3600.),
	}
}
