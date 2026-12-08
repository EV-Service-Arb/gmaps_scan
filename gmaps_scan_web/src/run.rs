//! A study run: for the first time, or again over answers that aged. Who buys it is the CLI's to say;
//! here is what it says before, the confirming, and the panel's pull of the study shown.
use std::time::Duration;

use ev_lib::uikit_leptos::{AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle};
use gmaps_scan_core::{MAX_DEPTH, MAX_PRECISION, Reach, Searches};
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

/// Whoever buys the searches a study lacks.
#[cfg(feature = "ssr")]
pub trait Buyer: Send + Sync {
	fn quote(&self, def: &gmaps_scan_core::Definition, reach: Reach) -> eyre::Result<Quote>;
	/// What `def` lacks at `order`'s reach, bought, and its `again` of what is held; what came of it is
	/// held once this returns. `told` hears it as it goes.
	fn run(&self, def: &gmaps_scan_core::Definition, order: Order, told: &mut dyn FnMut(Told)) -> eyre::Result<()>;
}

/// What a buyer tells of a pull under way, each search by the node it is asked from (`Ask.node.at`).
#[cfg(feature = "ssr")]
#[derive(Debug)]
pub enum Told {
	/// A round of what the study lacks.
	Round { nodes: Vec<[f64; 2]> },
	/// One search of it answered.
	Answered { node: [f64; 2] },
}

/// Which of the answers held of a study a run asks again.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Again {
	Every,
	/// Every one at least this old.
	Older(Duration),
	Nothing,
}

/// A run: how far it reaches, and which of what is held it asks again.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Order {
	pub reach: Reach,
	pub again: Again,
}

/// What a run buys.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Quote {
	pub searches: Searches,
	/// Of the answers held, which the run is in place of. `None` for a study nothing is held of.
	pub oldest_days: Option<f64>,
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
pub fn Confirm(state: State, at: (Option<String>, String), quote: Quote) -> impl IntoView {
	let Quote { searches, oldest_days } = quote;
	let title = StoredValue::new(match &at.0 {
		Some(c) => format!("Run {c} in {}?", at.1),
		None => format!("Run {}?", at.1),
	});
	let held = match oldest_days {
		Some(d) => format!("What is held of it, the oldest {d:.0} d, is asked again"),
		None => "Nothing is held of it".to_owned(),
	};
	let what = StoredValue::new(format!("{held}: {}.", searched(searches)));
	let at = StoredValue::new(at);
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
					<AlertDialogFooter>
						<AlertDialogCancel>"Cancel"</AlertDialogCancel>
						<AlertDialogAction on_click=Callback::new(move |_| crate::map::run(
							state,
							at.get_value(),
							Again::Every,
						))>"Buy"</AlertDialogAction>
					</AlertDialogFooter>
				</AlertDialogContent>
			</AlertDialog>
		</div>
	}
}

/// How far a run reaches: pages per search, and the lattice's step.
#[component]
pub fn Reaching(state: State) -> impl IntoView {
	let reach = move || state.reach.get().expect("set at boot, before any study is open");
	let set = move |f: &dyn Fn(&mut Reach)| state.reach.update(|r| f(r.as_mut().expect("set at boot, before any study is open")));
	view! {
		<div class="row reach">
			<label title="pages of 20 each search goes down: a page is billed whatever it holds">
				"pages"
				<select on:change=move |ev| {
					let v = event_target_value(&ev);
					set(
						&|r| r.depth = (v != "all").then(|| v.parse().expect("an option's value is its number")),
					);
				}>
					{(1..MAX_DEPTH)
						.map(|d| {
							view! {
								<option value=d prop:selected=move || reach().depth == Some(d)>
									{d}
								</option>
							}
						})
						.collect_view()} <option value="all" prop:selected=move || reach().depth.is_none()>
						"all"
					</option>
				</select>
			</label>
			<label title="the lattice's step, halved or doubled: finer asks again only where a search was cut short">
				"step"
				<select on:change=move |ev| {
					let v = event_target_value(&ev).parse().expect("an option's value is its number");
					set(&|r| r.precision = v);
				}>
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
	let spendable = move || state.certain.get() && !state.running.get();
	// which button the run under way shows on; none for one the picker ran
	let pressed = RwSignal::new(None::<&'static str>);
	Effect::new(move |_| {
		if !state.running.get() {
			pressed.set(None);
		}
	});
	let pull = move |again, button| {
		pressed.set(Some(button));
		let at = crate::map::at(state).expect("shown under a study");
		crate::map::run(state, at, again)
	};
	let progress = move || {
		let at = crate::map::at(state);
		match state.pulling.get().filter(|(of, _)| Some(of) == at.as_ref()) {
			Some((_, p)) => {
				let (done, asked) = p.sum();
				format!("{done}/{asked} searches")
			}
			None => "Pulling …".to_owned(),
		}
	};
	move || {
		let held = state.summary.get()?.trade.is_some();
		crate::map::at(state)?.0?; // the grid alone is nobody's to buy
		let lacking = state.model.with_value(|m| m.as_ref()?.payload.notice.as_ref()?.missing);
		let busy = move |button| state.running.get() && pressed.get().unwrap_or(if lacking.is_some() { "pull" } else { "refresh" }) == button;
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
									false => format!("Pull data ({n}+ searches)"),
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
									(false, Some(n)) => format!("Refresh data, and pull the {n}+ lacking"),
									(false, None) => "Refresh data".to_owned(),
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
									"Spends Places quota: served without --spend-real-quota-i-am-human."
								</div>
							}
						})
				}}
			</div>
		})
	}
}

/// Of a quote: what is expected, up to the most it can come to.
fn searched(s: Searches) -> String {
	match s.expected {
		Some(e) => format!("≈{e:.0} Places searches, up to {}", s.at_most),
		None => format!("{} Places searches, and whatever is behind them, up to {}", s.first, s.at_most),
	}
}

/// A pull so far.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub(crate) struct Progress {
	/// Each node asked from, and of its searches how many are asked and how many answered.
	pub nodes: Vec<([f64; 2], u32, u32)>,
}
impl Progress {
	#[cfg(feature = "ssr")]
	pub(crate) fn hear(&mut self, told: Told) {
		match told {
			Told::Round { nodes } =>
				for at in nodes {
					match self.nodes.iter_mut().find(|n| n.0 == at) {
						Some(n) => n.1 += 1,
						None => self.nodes.push((at, 1, 0)),
					}
				},
			Told::Answered { node } => {
				let n = self.nodes.iter_mut().find(|n| n.0 == node).expect("a search answered is of a round told");
				n.2 += 1;
				assert!(n.2 <= n.1, "{node:?} answered more searches than it was asked");
			}
		}
	}

	/// Of the node at `at`: answered, asked.
	#[cfg(feature = "hydrate")]
	pub(crate) fn of(&self, at: [f64; 2]) -> [u32; 2] {
		self.nodes.iter().find(|n| n.0 == at).map_or([0, 0], |n| [n.2, n.1])
	}

	/// Searches answered, asked.
	fn sum(&self) -> (u32, u32) {
		self.nodes.iter().fold((0, 0), |(d, a), n| (d + n.2, a + n.1))
	}
}
