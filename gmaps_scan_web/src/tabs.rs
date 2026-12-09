//! The tab bar, the study picker and the key bindings behind them.
//!
//! A tab is one study's snapshot of the controls — λ, layer, tiers, pins, the open card — and the
//! `Model` those controls read. Switching writes the live signals back into the tab being left and
//! reads the next one into them; there is never a second `google.maps` instance.
//!
//! ```text
//!   GET /studies.json   categories, locations: the two axes the CLI was given
//!        │
//!   ┌────┴──── t ─→ Pool::Study    a field per axis, what and where; Load spends the pair
//!   │  Picker                      ↑ also where the page starts
//!   │                              the category field ends in NO_TRADE — the city, unpriced
//!   └───────── f ─→ Pool::Open     filter the open tabs, switch to one
//! ```
//!
//! One field per axis rather than one list of every pairing: a study is a point on a product, and an
//! agglomeration times a trade list is a long list to read when what you know is one coordinate.
//! Both fields are live at once, so a pairing is two choices in either order — which is what a step
//! sequence could not do, having already spent the first choice by the time the second is on
//! screen. Neither field loads anything on its own; Load spends the pair, and marks whichever
//! field is still empty. Run buys the pair again, whole (`run`), then loads it. Both open on the active tab's.
//!
//! [`NO_TRADE`] sits at the end of the category field rather than at its head: a city on its own is the
//! cheap question, not the usual one, and the highlight opens on whatever a field's first row is.
//!
//! Chrome consumes `Ctrl+T`, `Ctrl+W` and `Ctrl+1..9` before a page sees them, so the defaults are
//! bare keys. The map affords it: the keymap stands aside while a text input has the caret.
#[cfg(feature = "ssr")]
use std::path::PathBuf;

use ev_lib::uikit_leptos::{Button, ButtonVariant, Command, CommandEmpty, CommandInput, CommandItem, CommandList, Popover, PopoverContent, PopoverTrigger};
use gmaps_scan_core::{Area, Cover, Definition, rank::fold};
use leptos::prelude::*;
use serde::{Deserialize, Serialize};

use crate::map::State;

/// The last row of the category field: a location built from the statistical archive alone, which
/// is every layer a trade did not add and not one billed call.
pub const NO_TRADE: &str = "(no category · grid only)";

/// The last row of the location field: an area not studied yet.
const NEW_AREA: &str = "+ new area";

/// The radii the radius field offers every site, in km, besides those it is held at.
const KM: [f64; 9] = [1., 2., 3., 5., 8., 13., 20., 30., 50.];

/// The picker's frame. Tailwind over the kit's tokens, like the `Command`s inside it; `map.css` does
/// not reach in.
const PICKER: &str = "absolute inset-x-0 top-12 z-9 mx-auto flex w-fit items-end gap-2 rounded-lg border border-border bg-background p-2 text-ink shadow-lg";

/// Which set the picker is filtering, and so how many fields it puts up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pool {
	/// The product served, as one field per axis and a radius. Loading the pair opens the tab.
	Study,
	/// The open tabs; loading one switches to it.
	#[cfg(feature = "hydrate")]
	Open,
}
/// The bare keys, one per action. Digits jump to a tab by position and are not rebindable — there is
/// nothing to rebind them to.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)] // a binding added since the file was written was never rebound
pub struct Keymap {
	pub prev: String,
	pub next: String,
	pub close: String,
	pub open: String,
	pub find: String,
}
impl Keymap {
	/// In the order the settings panel lists them.
	fn rows(&self) -> [(&'static str, &str); 5] {
		[
			("previous tab", &self.prev),
			("next tab", &self.next),
			("close the tab", &self.close),
			("open a study", &self.open),
			("find an open tab", &self.find),
		]
	}

	#[cfg(feature = "hydrate")]
	pub fn set(&mut self, label: &str, key: String) {
		let slot = match label {
			"previous tab" => &mut self.prev,
			"next tab" => &mut self.next,
			"close the tab" => &mut self.close,
			"open a study" => &mut self.open,
			"find an open tab" => &mut self.find,
			other => unreachable!("the panel only lists rows(): {other:?}"),
		};
		*slot = key;
	}
}

impl Default for Keymap {
	fn default() -> Self {
		Self {
			prev: "[".to_owned(),
			next: "]".to_owned(),
			close: "w".to_owned(),
			open: "t".to_owned(),
			find: "f".to_owned(),
		}
	}
}

/// Config, not data: a keyboard layout is how this machine is driven, and it does not sit beside the
/// pins.
#[server(input = leptos::server_fn::codec::Json)]
pub async fn save_keys(keys: Keymap) -> Result<(), ServerFnError> {
	let json = serde_json::to_string_pretty(&keys).map_err(|e| ServerFnError::new(format!("{e}")))?;
	std::fs::write(path()?, json).map_err(|e| ServerFnError::new(format!("writing the key file: {e}")))
}

#[server]
pub async fn load_keys() -> Result<Option<Keymap>, ServerFnError> {
	match std::fs::read_to_string(path()?) {
		Ok(s) => Ok(Some(serde_json::from_str(&s).map_err(|e| ServerFnError::new(format!("parsing the key file: {e}")))?)),
		Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
		Err(e) => Err(ServerFnError::new(format!("reading the key file: {e}"))),
	}
}

#[component]
pub fn TabBar(state: State) -> impl IntoView {
	view! {
		<div id="tabs">
			{move || {
				state
					.tabs
					.get()
					.into_iter()
					.enumerate()
					.map(|(i, t)| {
						view! {
							<span
								class="tab"
								class:on=move || state.active.get() == i
								on:click=move |_| crate::map::activate(state, i)
							>
								<span class="name" title=t.label.clone()>
									{t.label.clone()}
								</span>
								<span
									class="x"
									title="close"
									on:click=move |ev| {
										ev.stop_propagation();
										crate::map::close(state, i);
									}
								>
									"●"
								</span>
							</span>
						}
					})
					.collect_view()
			}} <span class="adds">
				<span
					class="tab add"
					title="open a study"
					on:click=move |_| state.picker.set(Some(Pool::Study))
				>
					"+"
				</span>
			</span>
			<span
				id="placesKey"
				title="Google Places keys"
				on:click=move |_| state.places_keys.update(|v| *v = !*v)
			>
				"🔑"
			</span>
			<span
				id="gear"
				title="key bindings"
				on:click=move |_| {
					state.arming.set(None);
					state.settings.update(|v| *v = !*v);
				}
			>
				"⚙"
			</span>
		</div>
	}
}

/// `Pool::Study` is one [`Field`] per axis and a Load: each field filters and picks on its own, and
/// only Load spends the pair. `Pool::Open` is one `Command` whose pick is the switch. `Escape`
/// is `map::key`'s, which the field lets through.
#[component]
pub fn Picker(state: State, pool: Pool) -> impl IntoView {
	let root = NodeRef::<leptos::html::Div>::new();
	// the overlay is modal, so typing goes to its first field
	Effect::new(move |_| {
		use leptos::wasm_bindgen::JsCast;
		if let Some(el) = root.get() {
			el.query_selector("input")
				.expect("a valid selector")
				.expect("every pool puts up a field")
				.unchecked_into::<leptos::web_sys::HtmlElement>()
				.focus()
				.expect("the picker's field takes focus");
		}
	});
	match pool {
		Pool::Study => {
			// the outer `None` is no pick; the inner one is NO_TRADE, the row the server has no file for
			let (t, l) = crate::map::at(state).unzip();
			let shown = l.and_then(|l| state.locations.with_untracked(|v| v.iter().find(|(at, _)| *at == l).map(|(_, a)| a.clone())));
			let trade = RwSignal::new(t);
			let (site, radius) = (RwSignal::new(shown.clone()), RwSignal::new(shown.as_ref().map(cover)));
			let tried = RwSignal::new(false);
			// the category field opens with the picker, so typing goes to it
			let (what, place) = (RwSignal::new(true), RwSignal::new(false));
			let spend = move |run: bool| match (trade.get_untracked(), site.get_untracked(), radius.get_untracked()) {
				(Some(trade), Some(site), Some(radius)) => {
					state.picker.set(None);
					let area = framed(&site, radius).expect("a site is picked at a radius it takes");
					crate::map::pick(state, trade, area, run);
				}
				_ => tried.set(true),
			};
			let sites = move || {
				let mut out: Vec<Area> = Vec::new();
				for (_, a) in state.locations.get() {
					if !out.iter().any(|o| same_site(o, &a)) {
						out.push(a);
					}
				}
				out
			};
			view! {
				<div id="picker" class=PICKER node_ref=root>
					<Field
						placeholder="what is being sold"
						empty="no such category"
						open=what
						shown=Signal::derive(move || {
							trade.get().map(|t| t.unwrap_or_else(|| NO_TRADE.to_owned()))
						})
						invalid=Signal::derive(move || tried.get() && trade.with(Option::is_none))
					>
						{move || {
							state
								.categories
								.get()
								.into_iter()
								.map(Some)
								.chain([None])
								.map(|t| {
									let name = match &t {
										Some(t) => t.clone(),
										None => NO_TRADE.to_owned(),
									};
									let at = t.clone();
									view! {
										<Pick
											name
											picked=Signal::derive(move || trade.with(|p| p.as_ref() == Some(&at)))
											on_select=Callback::new(move |_| {
												trade.set(Some(t.clone()));
												what.set(false);
												if site.with_untracked(Option::is_none) {
													place.set(true);
												}
											})
										/>
									}
								})
								.collect_view()
						}}
					</Field>
					<Field
						placeholder="and where"
						empty="no such location"
						open=place
						shown=Signal::derive(move || site.get().map(|a| label(&sites(), &a)))
						invalid=Signal::derive(move || tried.get() && site.with(Option::is_none))
					>
						{move || {
							let all = sites();
							all
								.iter()
								.map(|a| {
									let (at, a) = (a.clone(), a.clone());
									view! {
										<Pick
											name=label(&all, &a)
											picked=Signal::derive(move || {
												site.with(|p| p.as_ref().is_some_and(|p| same_site(p, &at)))
											})
											on_select=Callback::new(move |_| {
												if radius.get_untracked().and_then(|r| framed(&a, r)).is_none() {
													radius.set(Some(cover(&a)));
												}
												site.set(Some(a.clone()));
												place.set(false);
												if trade.with_untracked(Option::is_none) {
													what.set(true);
												}
											})
										/>
									}
								})
								.collect_view()
						}}
						<CommandItem
							value=NEW_AREA.to_owned()
							on_select=Callback::new(move |_| {
								state.picker.set(None);
								state.area_form.set(true);
							})
						>
							<span class="truncate">{NEW_AREA}</span>
						</CommandItem>
					</Field>
					<div class="row reach">
						<label title="the circle the study frames: a city's Core or Hull, or a radius about its centre">
							"radius"
							<select
								id="radius"
								prop:disabled=move || site.with(Option::is_none)
								on:change=move |ev| {
									let v = event_target_value(&ev);
									radius
										.set(
											Some(
												match v.as_str() {
													"core" => Cover::Core,
													"hull" => Cover::Hull,
													m => Cover::Radius(m.parse().expect("an option's value is its metres")),
												},
											),
										);
								}
							>
								{move || {
									let Some(at) = site.get() else { return Vec::new() };
									let mut km: Vec<f64> = KM.iter().map(|k| k * 1000.).collect();
									for (_, a) in state.locations.get() {
										if let (true, Cover::Radius(m)) = (same_site(&a, &at), cover(&a)) {
											km.push(m);
										}
									}
									km.sort_by(f64::total_cmp);
									km.dedup();
									let city = matches!(at, Area::City { .. });
									[(city, Cover::Core, "core".to_owned()), (city, Cover::Hull, "hull".to_owned())]
										.into_iter()
										.filter(|(city, ..)| *city)
										.map(|(_, c, v)| (c, v))
										.chain(km.into_iter().map(|m| (Cover::Radius(m), m.to_string())))
										.map(|(c, v)| {
											view! {
												<option value=v prop:selected=move || radius.get() == Some(c)>
													{c.to_string()}
												</option>
											}
										})
										.collect::<Vec<_>>()
								}}
							</select>
						</label>
					</div>
					<Button on_click=Callback::new(move |_| spend(false))>"Load"</Button>
					<crate::run::Reaching state />
					<Button
						variant=ButtonVariant::Outline
						title="buy everything this study is built from, whatever of it is held"
						disabled=Signal::derive(move || trade.with(|t| matches!(t, Some(None))))
						on_click=Callback::new(move |_| spend(true))
					>
						"Run"
					</Button>
				</div>
			}
			.into_any()
		}
		#[cfg(feature = "hydrate")]
		Pool::Open => view! {
			<div id="picker" class=PICKER node_ref=root>
				<Command class="w-80 border border-border">
					<CommandInput placeholder="find an open tab" />
					<CommandList>
						<CommandEmpty>"no such tab"</CommandEmpty>
						{move || {
							state
								.tabs
								.get()
								.into_iter()
								.enumerate()
								.map(|(i, t)| {
									let label = t.label;
									view! {
										<CommandItem
											value=label.clone()
											on_select=Callback::new(move |_| {
												state.picker.set(None);
												crate::map::activate(state, i);
											})
										>
											<span class="truncate">{label.clone()}</span>
										</CommandItem>
									}
								})
								.collect_view()
						}}
					</CommandList>
				</Command>
			</div>
		}
		.into_any(),
	}
}

/// Click a key, then press the new one — the press is read off the document, in `map::key`.
#[component]
pub fn Settings(state: State) -> impl IntoView {
	view! {
		<div id="settings" class="panel">
			<h4>"Keys"</h4>
			{move || {
				state
					.keys
					.get()
					.rows()
					.map(|(label, key)| {
						let key = key.to_owned();
						view! {
							<div class="row">
								<label>{label}</label>
								<button class="sec" on:click=move |_| state.arming.set(Some(label))>
									{move || {
										if state.arming.get() == Some(label) { "…".to_owned() } else { key.clone() }
									}}
								</button>
							</div>
						}
					})
					.collect_view()
			}}
			<div class="note">
				"1–9 jump to a tab, 0 to the last. Click a key, then press the new one."
			</div>
			<button on:click=move |_| {
				state.arming.set(None);
				state.settings.set(false);
			}>"Close"</button>
		</div>
	}
}

/// A location of a kind the page makes: a city by its commune, framed by its Core or its Hull, or a
/// point on the map, by a name and a radius.
#[component]
pub fn NewArea(state: State) -> impl IntoView {
	use gmaps_scan_core::{LatLng, Sampling};
	let mode = RwSignal::new(Mode::Core);
	let country = RwSignal::new(state.countries.with_untracked(|c| c.first().cloned()));
	let query = RwSignal::new(String::new());
	let commune: RwSignal<Option<(String, String)>> = RwSignal::new(None);
	let name = RwSignal::new(String::new());
	let radius_km = RwSignal::new(2.);
	let rings = RwSignal::new(false);
	// fetched once a city is asked for: the first list is a scan of the whole archive
	let communes = LocalResource::new(move || {
		let c = country.get();
		async move {
			match c {
				Some(c) => crate::map::communes(c).await,
				None => Err("no country is served".to_owned()),
			}
		}
	});
	let found = move || -> Result<Vec<(String, String, u64)>, String> {
		let q = fold(&query.get());
		let mut all: Vec<(String, String, u64)> = communes.get().ok_or_else(|| "listing the communes …".to_owned())??;
		all.retain(|(_, n, _)| !q.is_empty() && fold(n).contains(&q));
		all.sort_by_key(|r| std::cmp::Reverse(r.2));
		all.truncate(8);
		Ok(all)
	};
	let made = move || -> Option<Area> {
		let country = country.get()?.parse().ok()?;
		Some(match mode.get() {
			Mode::Core | Mode::Hull => {
				let (place, name) = commune.get()?;
				Area::City {
					slug: slug(&name)?,
					country,
					place,
					cover: if mode.get() == Mode::Core { Cover::Core } else { Cover::Hull },
				}
			}
			Mode::Point => {
				let at = state.marked.get()?;
				Area::Point {
					slug: slug(&name.get())?,
					country,
					center: LatLng { lat: at[0], lng: at[1] },
					radius_m: radius_km.get() * 1000.,
					sampling: if rings.get() { Sampling::Rings } else { Sampling::Lattice },
				}
			}
		})
	};
	view! {
		<div class="panel" id="newArea">
			<div class="acts">
				<button class="act no" title="close" on:click=move |_| state.area_form.set(false)>
					"✕"
				</button>
			</div>
			<h4>"New area"</h4>
			<div class="row">
				{[(Mode::Core, "city · Core"), (Mode::Hull, "city · Hull"), (Mode::Point, "point")]
					.into_iter()
					.map(|(m, label)| {
						let id = format!("mode-{label}");
						view! {
							<input
								type="radio"
								name="mode"
								id=id.clone()
								prop:checked=move || mode.get() == m
								on:change=move |_| mode.set(m)
							/>
							<label for=id>{label}</label>
						}
					})
					.collect_view()}
			</div>
			{move || {
				(state.countries.with(Vec::len) > 1)
					.then(|| {
						view! {
							<select on:change=move |ev| {
								country.set(Some(event_target_value(&ev)))
							}>
								{state
									.countries
									.get()
									.into_iter()
									.map(|c| {
										let on = c.clone();
										view! {
											<option prop:selected=move || {
												country.with(|x| x.as_ref() == Some(&on))
											}>{c}</option>
										}
									})
									.collect_view()}
							</select>
						}
					})
			}}
			{move || match mode.get() {
				Mode::Core | Mode::Hull => {
					view! {
						<input
							type="text"
							id="commune"
							placeholder="commune"
							prop:value=move || query.get()
							on:input=move |ev| {
								query.set(event_target_value(&ev));
								commune.set(None);
							}
						/>
						{move || match found() {
							Err(e) => view! { <div class="note">{e}</div> }.into_any(),
							Ok(rows) => {
								rows
									.into_iter()
									.map(|(code, n, people)| {
										let (c, picked) = ((code.clone(), n.clone()), code.clone());
										view! {
											<div
												class="cat commune"
												class:on=move || commune.with(|p| p.as_ref().is_some_and(|p| p.0 == picked))
												on:click=move |_| commune.set(Some(c.clone()))
											>
												{format!("{n} · {code} · {people} people")}
											</div>
										}
									})
									.collect_view()
									.into_any()
							}
						}}
					}
						.into_any()
				}
				Mode::Point => {
					view! {
						<input
							type="text"
							id="pointName"
							placeholder="name (required)"
							prop:value=move || name.get()
							on:input=move |ev| name.set(event_target_value(&ev))
						/>
						<div class="row">
							<label for="pointKm">"radius"</label>
							<input
								type="number"
								id="pointKm"
								min="0.2"
								max="50"
								step="0.1"
								prop:value=move || radius_km.get().to_string()
								on:input=move |ev| {
									if let Ok(v) = event_target_value(&ev).parse::<f64>() {
										radius_km.set(v);
									}
								}
							/>
							<span>"km"</span>
						</div>
						<div class="row">
							<input
								type="checkbox"
								id="pointRings"
								prop:checked=move || rings.get()
								on:change=move |ev| rings.set(event_target_checked(&ev))
							/>
							<label for="pointRings">"on rings about it, not a lattice"</label>
						</div>
						<div class="note">
							{move || match state.marked.get() {
								Some(at) => {
									format!("at {:.5}, {:.5} — right-click the map to move it", at[0], at[1])
								}
								None => "right-click the map where it is".to_owned(),
							}}
						</div>
					}
						.into_any()
				}
			}}
			<button
				id="makeArea"
				prop:disabled=move || made().is_none()
				on:click=move |_| crate::map::pick(
					state,
					None,
					made().expect("disabled without one"),
					false,
				)
			>
				"Make it"
			</button>
		</div>
	}
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
	Core,
	Hull,
	Point,
}

/// Where an area stands, whatever circle it frames: one row of the location field.
fn same_site(a: &Area, b: &Area) -> bool {
	match (a, b) {
		(Area::City { slug, country, place, .. }, Area::City { slug: s, country: c, place: p, .. }) => (slug, country, place) == (s, c, p),
		(
			Area::Point {
				slug, country, center, sampling, ..
			},
			Area::Point {
				slug: s,
				country: c,
				center: x,
				sampling: m,
				..
			},
		) => (slug, country, center, sampling) == (s, c, x, m),
		_ => false,
	}
}

/// A site's row: its slug, with its id where another site of `all` shares the slug.
fn label(all: &[Area], a: &Area) -> String {
	let slug = a.slug();
	match all.iter().filter(|o| o.slug() == slug).count() {
		1 => slug.to_owned(),
		_ => format!("{slug} @{}", &Definition { area: a.clone(), category: None }.id()[..8],),
	}
}

/// The circle `a` frames, as a city's cover.
fn cover(a: &Area) -> Cover {
	match a {
		Area::City { cover, .. } => *cover,
		Area::Point { radius_m, .. } => Cover::Radius(*radius_m),
	}
}

/// `a` framing `cover`; none for a point, which has no Core or Hull.
fn framed(a: &Area, cover: Cover) -> Option<Area> {
	let mut a = a.clone();
	match (&mut a, cover) {
		(Area::City { cover: c, .. }, cover) => *c = cover,
		(Area::Point { radius_m, .. }, Cover::Radius(m)) => *radius_m = m,
		(Area::Point { .. }, Cover::Core | Cover::Hull) => return None,
	}
	Some(a)
}

/// `[a-z0-9-]`, out of a name; none out of one with no letter or digit.
fn slug(name: &str) -> Option<String> {
	let folded = fold(name);
	let s: String = folded.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-");
	(!s.is_empty()).then(|| s.chars().take(64).collect::<String>().trim_end_matches('-').to_owned())
}

#[cfg(feature = "ssr")]
fn path() -> Result<PathBuf, ServerFnError> {
	xdg::BaseDirectories::with_prefix("gmaps_scan")
		.place_config_file("keys.json")
		.map_err(|e| ServerFnError::new(format!("placing the key file: {e}")))
}

/// A combobox: the pick reads on the field, and the list opens under it, filtered by what is typed,
/// until a pick or Escape closes it.
#[component]
fn Field(placeholder: &'static str, empty: &'static str, open: RwSignal<bool>, shown: Signal<Option<String>>, invalid: Signal<bool>, children: ChildrenFn) -> impl IntoView {
	let (body, children) = (NodeRef::<leptos::html::Div>::new(), StoredValue::new(children));
	Effect::new(move |_| {
		use leptos::wasm_bindgen::JsCast;
		if let Some(el) = body.get() {
			el.query_selector("input")
				.expect("a valid selector")
				.expect("the list is under a search")
				.unchecked_into::<leptos::web_sys::HtmlElement>()
				.focus()
				.expect("the search takes focus");
		}
	});
	view! {
		<div data-invalid=move || invalid.get().to_string()>
			<Popover
				open=Signal::derive(move || open.get())
				on_open_change=Callback::new(move |o| open.set(o))
			>
				<PopoverTrigger class="flex h-(--control-h-md) w-64 items-center justify-between gap-2 rounded-control border border-input bg-transparent px-3 text-sm shadow-xs outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 in-data-[invalid=true]:border-accent-error">
					{move || match shown.get() {
						Some(n) => {
							view! {
								<span class="truncate" title=n.clone()>
									{n.clone()}
								</span>
							}
								.into_any()
						}
						None => view! { <span class="truncate text-ink-soft">{placeholder}</span> }.into_any(),
					}}
					<svg
						xmlns="http://www.w3.org/2000/svg"
						viewBox="0 0 24 24"
						fill="none"
						stroke="currentColor"
						stroke-width="2"
						stroke-linecap="round"
						stroke-linejoin="round"
						class="size-4 shrink-0 text-ink-soft"
						aria-hidden="true"
					>
						<path d="m7 15 5 5 5-5"></path>
						<path d="m7 9 5-5 5 5"></path>
					</svg>
				</PopoverTrigger>
				<PopoverContent align="start" class="mt-1 w-64 p-0">
					<div node_ref=body>
						<Command>
							<CommandInput placeholder="search" />
							<CommandList>
								<CommandEmpty>{empty}</CommandEmpty>
								{children.with_value(|c| c())}
							</CommandList>
						</Command>
					</div>
				</PopoverContent>
			</Popover>
		</div>
	}
}

/// A row that stays marked once picked, whatever the query does after.
#[component]
fn Pick(name: String, picked: Signal<bool>, on_select: Callback<String>) -> impl IntoView {
	view! {
		<CommandItem value=name.clone() on_select>
			<span class="truncate" title=name.clone()>
				{name.clone()}
			</span>
			{move || {
				picked
					.get()
					.then(|| {
						view! {
							<svg
								xmlns="http://www.w3.org/2000/svg"
								viewBox="0 0 24 24"
								fill="none"
								stroke="currentColor"
								stroke-width="2"
								stroke-linecap="round"
								stroke-linejoin="round"
								class="ml-auto text-primary-ink"
								role="img"
								aria-label="picked"
							>
								<path d="M20 6 9 17l-5-5"></path>
							</svg>
						}
					})
			}}
		</CommandItem>
	}
}
