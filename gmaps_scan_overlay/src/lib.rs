#![doc = include_str!("../README.md")]
use std::{
	cell::RefCell,
	rc::{Rc, Weak},
};

use gmaps_scan_core::{
	HeldOut, LatLng, Model, Payload, Reach,
	grid::Bbox,
	model::{Ages, HAZE, LEVELS, LayerRef, LayerSpec, Selection, Summary, TradeLayer, categories, fmt, haze, layer_id, ramp, world_x, world_y},
	payload::Scale,
	pull::Progress,
};
use js_sys::Function;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tsify::Tsify;
use wasm_bindgen::prelude::*;

use crate::scene::Scene;

mod scan;
mod scene;

pub use scan::{ScanRead, ScanSetup};

/// Full, partial and no reuse. No blue: that is the pressure field's.
const REUSE: [&str; 3] = ["#3fb950", "#d29922", "#9aa0a6"];

/// A node a study asks nothing of: the location on its own.
const UNASKED: &str = "#ffffff";
/// A host's pins: nothing else on the map is yellow.
const PIN: &str = "#ffd400";
type Hooks = (
	Closure<dyn Fn(f64, f64, f64, f64)>,
	Closure<dyn Fn(usize)>,
	Closure<dyn Fn(f64, f64) -> Option<String>>,
	Closure<dyn Fn(f64, f64)>,
	Closure<dyn Fn(String)>,
);
/// What the host is told: what the shown payload is (on every `show`), what is drawn in view, why the
/// map is less than asked, and where a mark was left, whether or not a study is shown.
#[derive(Serialize, Tsify)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum Event {
	Data(Option<Summary>),
	Legend(Box<Legend>),
	Notice(Notice),
	Mark(LatLng),
	/// A competitor's dot was clicked: its index in `Payload.trade.pois`.
	Competitor(usize),
	/// A host's pin was clicked: its id.
	Pin(String),
}

/// A point the host marks on the map, drawn until its next `pins`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct Pin {
	/// The host's, told back on a click.
	pub id: String,
	pub lat: f64,
	pub lng: f64,
	/// Written on it: a sweep's rank.
	pub label: Option<String>,
}

/// What is drawn in view. `cells` 0, `levels` null and `in_view` 0 are each a layer that draws
/// nothing.
#[derive(Clone, Deserialize, PartialEq, Serialize, Tsify)]
pub struct Legend {
	pub heat: Option<Heat>,
	pub pressure: Option<Pressure>,
	pub competitors: Option<Competitors>,
	/// How old the answers naming the competitors shown are, as of the study's `show`; null without
	/// one shown.
	pub ages: Option<Ages>,
	/// The sampling lattice drawn; null while it is off.
	pub grid: Option<Grid>,
}

#[derive(Clone, Deserialize, PartialEq, Serialize, Tsify)]
pub struct Grid {
	/// Of the tiles at the reach's precision.
	pub step_m: f64,
	/// Of those, how many a pull asks, and how many its cut leaves out.
	pub tiles: usize,
	pub cut: usize,
	/// Of the tiles a pull starts from, those whose asks are all held and none older than `older`,
	/// some, and none; null without a category.
	pub reuse: Option<[usize; 3]>,
	/// The colour of each of those three.
	pub colors: [String; 3],
}

#[derive(Clone, Deserialize, PartialEq, Serialize, Tsify)]
pub struct Heat {
	/// A `Summary.layers[].id`.
	pub id: String,
	pub name: String,
	pub note: String,
	pub scale: Scale,
	pub stops: Vec<String>,
	pub cells: usize,
	pub ticks: Option<Vec<String>>,
	/// The competitor a coverage layer is about.
	pub focus: Option<String>,
}

#[derive(Clone, Deserialize, PartialEq, Serialize, Tsify)]
pub struct Pressure {
	pub stops: Vec<String>,
	pub note: String,
	pub levels: Option<Vec<Level>>,
}

#[derive(Clone, Deserialize, PartialEq, Serialize, Tsify)]
pub struct Level {
	pub q: f64,
	pub value: String,
}

#[derive(Clone, Deserialize, PartialEq, Serialize, Tsify)]
pub struct Competitors {
	pub in_view: usize,
}

/// Why the map is less than asked; a null `text` clears it.
#[derive(Serialize, Tsify)]
pub struct Notice {
	text: Option<String>,
	missing: Option<usize>,
}

#[wasm_bindgen]
pub struct Overlay {
	inner: Rc<RefCell<Inner>>,
}
#[wasm_bindgen]
impl Overlay {
	#[wasm_bindgen(constructor)]
	pub fn new(#[wasm_bindgen(unchecked_param_type = "google.maps.Map")] map: JsValue, #[wasm_bindgen(unchecked_param_type = "(event: Event) => void")] emit: Function) -> Overlay {
		let inner = Rc::new_cyclic(|me: &Weak<RefCell<Inner>>| {
			let (v, p, h, m, n) = (me.clone(), me.clone(), me.clone(), me.clone(), me.clone());
			let on_view = Closure::<dyn Fn(f64, f64, f64, f64)>::new(move |w, s, e, n| {
				let Some(inner) = v.upgrade() else { return };
				run(&inner, |i| {
					i.scene.view([w, s, e, n]);
					i.repaint()
				});
			});
			let on_poi = Closure::<dyn Fn(usize)>::new(move |at: usize| {
				let Some(inner) = p.upgrade() else { return };
				run(&inner, |i| {
					i.focus = at;
					let mut out = i.repaint();
					out.push(Event::Competitor(at));
					out
				});
			});
			let on_hover = Closure::<dyn Fn(f64, f64) -> Option<String>>::new(move |lat, lng| {
				let inner = h.upgrade()?;
				inner.borrow().hint([lat, lng])
			});
			let on_mark = Closure::<dyn Fn(f64, f64)>::new(move |lat, lng| {
				let Some(inner) = m.upgrade() else { return };
				run(&inner, |_| vec![Event::Mark(LatLng { lat, lng })]);
			});
			let on_pin = Closure::<dyn Fn(String)>::new(move |id: String| {
				let Some(inner) = n.upgrade() else { return };
				run(&inner, |_| vec![Event::Pin(id)]);
			});
			let scene = Scene::attach(
				&map,
				on_view.as_ref().unchecked_ref(),
				on_poi.as_ref().unchecked_ref(),
				on_hover.as_ref().unchecked_ref(),
				on_mark.as_ref().unchecked_ref(),
				on_pin.as_ref().unchecked_ref(),
			);
			RefCell::new(Inner {
				scene,
				emit,
				model: None,
				noticed: false,
				heat: None,
				tune: Tune::default(),
				now_s: 0.,
				field: false,
				focus: 0,
				dots: false,
				grid: true,
				older_s: None,
				reach: None,
				pulling: None,
				hide_imputed: false,
				legend: None,
				hooks: Some((on_view, on_poi, on_hover, on_mark, on_pin)),
			})
		});
		Overlay { inner }
	}

	/// A payload as placement wrote it, or none to take the study off the map. One that does not
	/// parse or build a model is a notice. `pulled` is a pull's answer: one carrying a notice was
	/// stopped part-way, and leaves the map on the study it had.
	pub fn show(&self, payload: Option<String>, pulled: bool) {
		run(&self.inner, |i| {
			let Some(payload) = payload else {
				return i.apply(None);
			};
			let built = serde_json::from_str::<Payload>(&payload)
				.map_err(|e| format!("the payload did not parse — {e}"))
				.and_then(|p| Model::try_new(p).map_err(|e| format!("{e:#}")));
			match built {
				Err(e) => vec![i.notice(Some(&e), None)],
				Ok(m) => match (&m.payload.notice, pulled) {
					(Some(n), true) => vec![i.notice(Some(&format!("nothing was replaced — {}", n.text)), n.missing)],
					(n, _) => {
						let mut out: Vec<Event> = match n {
							Some(n) => vec![i.notice(Some(&n.text), n.missing)],
							None => i.noticed.then(|| i.notice(None, None)).into_iter().collect(),
						};
						out.extend(i.apply(Some(Rc::new(m))));
						out
					}
				},
			}
		});
	}

	/// The heat layer by its `Summary.layers` id, or none. An id the shown study lacks is the host's mistake.
	pub fn heat(&self, id: Option<String>) -> Result<(), JsError> {
		if let Some(id) = &id
			&& !self.inner.borrow().model.as_ref().is_some_and(|m| m.layers().iter().any(|l| layer_id(&l.name) == *id))
		{
			return Err(JsError::new(&format!("the shown study offers no layer {id:?}")));
		}
		run(&self.inner, |i| {
			i.heat = id;
			i.repaint()
		});
		Ok(())
	}

	/// A tier, search or kind the shown study lacks is the host's mistake.
	pub fn tune(&self, #[wasm_bindgen(unchecked_param_type = "Tune")] t: JsValue) -> Result<(), JsError> {
		let tune: Tune = from_js(&t, "tune")?;
		if let Some(t) = self.inner.borrow().model.as_ref().and_then(|m| m.traded()) {
			let all = t.selection();
			let terms: Vec<String> = t.trade.terms.iter().map(|x| x.text.clone()).collect();
			for (asked, known, what) in [
				(tune.tiers.clone(), &all.tiers, "tier"),
				(tune.terms.clone(), &terms, "search"),
				(tune.kinds.clone(), &all.kinds, "kind"),
			] {
				if let Some(stray) = asked.iter().flatten().find(|k| !known.contains(k)) {
					return Err(JsError::new(&format!("tune: the shown study has no {what} {stray:?}, only {known:?}")));
				}
			}
		}
		run(&self.inner, |i| {
			i.tune = tune;
			i.place_dots();
			i.repaint()
		});
		Ok(())
	}

	pub fn pressure(&self, on: bool) {
		run(&self.inner, |i| {
			i.field = on;
			i.repaint()
		});
	}

	/// The shown study's competitor pressure under each point (`at`: lat, lng, lat, lng, …), as a
	/// percentile among its cells; none without a study of a trade shown, or where a point is off its cells.
	pub fn pressure_at(&self, at: Vec<f64>) -> Option<Vec<f64>> {
		let inner = self.inner.borrow();
		let m = inner.model.as_ref()?;
		let pressure = &m.traded()?.trade.pressure;
		let mut sorted = pressure.clone();
		sorted.sort_by(f64::total_cmp);
		at.chunks_exact(2)
			.map(|c| {
				m.cell_at([c[0], c[1]], false)
					.map(|i| sorted.partition_point(|v| *v <= pressure[i]) as f64 / sorted.len() as f64 * 100.)
			})
			.collect()
	}

	/// The shown study's demand under each point (`at`: lat, lng, lat, lng, …), as a percentile among its
	/// cells; none without a study of a trade with a demand shown, or where a point is off its cells.
	pub fn demand_at(&self, at: Vec<f64>) -> Option<Vec<f64>> {
		let inner = self.inner.borrow();
		let m = inner.model.as_ref()?;
		let demand = m.traded()?.demand()?;
		let mut sorted = demand.to_vec();
		sorted.sort_by(f64::total_cmp);
		at.chunks_exact(2)
			.map(|c| {
				m.cell_at([c[0], c[1]], false)
					.map(|i| sorted.partition_point(|v| *v <= demand[i]) as f64 / sorted.len() as f64 * 100.)
			})
			.collect()
	}

	pub fn competitors(&self, on: bool) {
		run(&self.inner, |i| {
			i.dots = on;
			i.place_dots();
			i.repaint()
		});
	}

	/// How far a pull reaches: the lattice is drawn at its precision, less what its cut leaves out.
	pub fn reach(&self, depth: u8, precision: i8, cut: u8) -> Result<(), JsError> {
		let reach = Reach { depth, precision, cut };
		reach.check().map_err(|e| JsError::new(&e.to_string()))?;
		run(&self.inner, |i| {
			i.reach = Some(reach);
			i.repaint()
		});
		Ok(())
	}

	/// The sampling lattice: each tile a pull starts from and its node, coloured by what of it is held.
	pub fn grid(&self, on: bool) {
		run(&self.inner, |i| {
			i.grid = on;
			i.repaint()
		});
	}

	/// How old, in seconds, a held answer may be and still count as reused; null: any.
	pub fn older(&self, secs: Option<f64>) {
		run(&self.inner, |i| {
			i.older_s = secs;
			i.repaint()
		});
	}

	/// A pull under way, as its host serves it; null once it ends. Each tile it starts from is badged with
	/// the listings under it answered and asked, coloured by how far along it is. Answers where it stands.
	#[wasm_bindgen(unchecked_return_type = "Left | null")]
	pub fn pulling(&self, #[wasm_bindgen(unchecked_param_type = "Progress | null")] progress: JsValue) -> Result<JsValue, JsError> {
		let progress: Option<Progress> = from_js(&progress, "pulling")?;
		let left = progress.as_ref().map(Progress::left);
		let tiles = match progress {
			None => None,
			Some(p) => {
				let i = self.inner.borrow();
				let (Some(m), Some(reach)) = (i.model.as_ref(), i.reach) else {
					return Err(JsError::new("pulling: of no study shown at a reach"));
				};
				let roots = m.payload.sampling.roots(reach);
				if let Some(t) = p.tiles.iter().find(|t| !roots.iter().any(|r| r.tile.covers(&t.tile))) {
					return Err(JsError::new(&format!("the pull asks of {:?}, under no tile this map draws", t.tile)));
				}
				Some(p.tiles.into_iter().map(|t| (t.tile, t.answered, t.asked)).collect())
			}
		};
		run(&self.inner, |i| {
			i.pulling = tiles;
			i.repaint()
		});
		Ok(js(&left))
	}

	/// What the shown study says of a point: a site's report under a trade, else its cell's; null with none
	/// shown. `name`: the trading name its what-if is scored under.
	#[wasm_bindgen(unchecked_return_type = "Report | null")]
	pub fn report(&self, lat: f64, lng: f64, label: Option<String>, name: Option<String>) -> JsValue {
		js(&self.inner.borrow().model.as_ref().map(|m| m.report([lat, lng], label.as_deref(), name.as_deref())))
	}

	/// The shown study's best `take` sites and their report; null without a demand.
	#[wasm_bindgen(unchecked_return_type = "Sweep | null")]
	pub fn sweep(&self, take: usize) -> JsValue {
		js(&self.inner.borrow().model.as_ref().and_then(|m| m.traded()?.sweep(take)))
	}

	/// The host's pins, replacing those drawn; a click is told as `pin`.
	pub fn pins(&self, #[wasm_bindgen(unchecked_param_type = "Pin[]")] pins: JsValue) -> Result<(), JsError> {
		let pins: Vec<Pin> = from_js(&pins, "pins")?;
		let drawn: Vec<serde_json::Value> = pins
			.iter()
			.map(|p| serde_json::json!({ "id": p.id, "lat": p.lat, "lng": p.lng, "label": p.label, "color": PIN }))
			.collect();
		self.inner.borrow().scene.pins(&serde_json::to_string(&drawn).expect("a Vec<Value> serialises"));
		Ok(())
	}

	pub fn opacity(&self, x: f64) {
		self.inner.borrow().scene.opacity(x);
	}

	/// Each cell as transparent as it is low on the ramp, under the opacity.
	pub fn fade(&self, on: bool) {
		self.inner.borrow().scene.fade(on);
	}

	#[wasm_bindgen(js_name = hideImputed)]
	pub fn hide_imputed(&self, on: bool) {
		run(&self.inner, |i| {
			i.hide_imputed = on;
			i.scene.hide_imputed(on);
			i.repaint()
		});
	}

	pub fn dispose(&self) {
		let mut i = self.inner.borrow_mut();
		i.scene.detach();
		i.hooks = None;
	}
}

/// `tune()`'s argument: which of the marks are shown — the dots, the counts and the ages. Each a list
/// of those shown; null: every one.
#[derive(Clone, Default, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct Tune {
	/// By `Summary.trade.tiers[].name`.
	#[serde(default)]
	tiers: Option<Vec<String>>,
	/// The searches a mark is sized on, by `Summary.trade.terms[].text`.
	#[serde(default)]
	terms: Option<Vec<String>>,
	/// The Places kinds, by `Summary.trade.categories[].kind`.
	#[serde(default)]
	kinds: Option<Vec<String>>,
}

struct Inner {
	scene: Scene,
	emit: Function,
	model: Option<Rc<Model>>,
	/// Whether the notice on screen is the shown study's, so the payload after it can clear it.
	noticed: bool,
	heat: Option<String>,
	tune: Tune,
	/// Unix seconds of the study's `show`, which the ages are read as of.
	now_s: f64,
	field: bool,
	/// Which competitor the coverage layers are about. The loudest until one is clicked.
	focus: usize,
	dots: bool,
	grid: bool,
	older_s: Option<f64>,
	reach: Option<Reach>,
	/// Of a pull under way, each tile it asks of, and its searches answered and asked.
	pulling: Option<Vec<(Bbox, u32, u32)>>,
	hide_imputed: bool,
	legend: Option<Legend>,
	/// Kept alive while attached: `paint.js` calls them on settle, on a dot's click, under the cursor
	/// and on a right click.
	hooks: Option<Hooks>,
}
impl Inner {
	/// What the cell under the cursor says; nothing off the study, or over a hidden cell.
	fn hint(&self, at: [f64; 2]) -> Option<String> {
		let m = self.model.as_ref()?;
		Some(m.tooltip(m.cell_at(at, self.hide_imputed)?))
	}

	fn notice(&mut self, text: Option<&str>, missing: Option<usize>) -> Event {
		self.noticed = text.is_some();
		Event::Notice(Notice {
			text: text.map(str::to_owned),
			missing,
		})
	}

	fn apply(&mut self, model: Option<Rc<Model>>) -> Vec<Event> {
		let changed = match (&model, &self.model) {
			(Some(a), Some(b)) => !Rc::ptr_eq(a, b),
			(a, b) => a.is_some() != b.is_some(),
		};
		self.scene.show(model.iter().cloned().collect());
		if changed {
			self.focus = 0;
			self.pulling = None; // of another lattice, until the host says
			self.now_s = js_sys::Date::now() / 1000.;
		}
		self.model = model;
		if self
			.heat
			.as_ref()
			.is_some_and(|h| !self.model.as_ref().is_some_and(|m| m.layers().iter().any(|l| layer_id(&l.name) == *h)))
		{
			self.heat = None;
		}
		self.place_dots();
		let mut out = vec![Event::Data(self.model.as_ref().map(|m| Summary::of(m)))];
		self.legend = None; // a new study's legend is said even when it reads the same
		out.extend(self.repaint());
		out
	}

	/// The payload's selection under `tune`; `None` without a trade.
	fn selection(&self, m: &Model) -> Option<Selection> {
		let t = m.traded()?;
		let mut sel = t.selection();
		if let Some(on) = &self.tune.tiers {
			sel.tiers.retain(|t| on.contains(t));
		}
		if let Some(on) = &self.tune.terms {
			sel.terms = t.trade.terms.iter().map(|x| on.contains(&x.text)).collect();
		}
		if let Some(on) = &self.tune.kinds {
			sel.kinds.retain(|k| on.contains(k));
		}
		Some(sel)
	}

	/// Coloured by Google category, as gop's own map colours them, so the panel's category list is
	/// a legend for what is on the map; what the selection hides off it.
	fn place_dots(&self) {
		let Some((t, sel)) = self.model.as_ref().filter(|_| self.dots).and_then(|m| Some((m.traded()?, self.selection(m)?))) else {
			self.scene.dots("[]");
			return;
		};
		let cats = categories(t.trade);
		self.scene.dots(&scene::dots(t, &sel, |p| {
			cats.iter().find(|c| c.kind == p.poi.category()).expect("the list was built from these same pois").color.clone()
		}));
	}

	fn repaint(&mut self) -> Vec<Event> {
		let Some(m) = self.model.clone() else {
			self.scene.heat(None);
			self.scene.field(None);
			self.scene.grid("[]");
			self.scene.draw();
			return self.say(Legend {
				heat: None,
				pressure: None,
				competitors: None,
				ages: None,
				grid: None,
			});
		};
		let grid = self.lattice(&m);
		let spec: Option<LayerSpec> = m.layers().into_iter().find(|l| Some(layer_id(&l.name)) == self.heat);
		let values: Vec<f64> = match spec.as_ref().map(|s| s.source) {
			None => vec![0.; m.n()],
			Some(LayerRef::Study(i)) => m.layer(i).to_vec(),
			Some(LayerRef::Trade(t)) => m.traded().expect("a model offers trade layers only with a trade").values(t, self.focus).into_owned(),
		};
		let heat = [values.as_slice()];
		self.scene.heat(spec.as_ref().map(|s| (heat.as_slice(), s.scale)));
		let press = m.traded().filter(|_| self.field).map(|t| [t.trade.pressure.as_slice()]);
		self.scene.field(press.as_ref().map(|p| p.as_slice()));
		let Some(drawn) = self.scene.draw() else { return Vec::new() };

		let heat = spec.zip(drawn.heat).map(|(s, (ticks, cells))| {
			let focus = matches!(s.source, LayerRef::Trade(TradeLayer::Share | TradeLayer::Seen))
				.then(|| Some(m.payload.trade.as_ref()?.pois.get(self.focus)?.poi.name.clone()))
				.flatten();
			Heat {
				id: layer_id(&s.name),
				name: s.name,
				note: s.note,
				scale: s.scale,
				stops: (0..=10)
					.map(|q| {
						let c = ramp(q as f64 / 10.);
						format!("rgb({:.0},{:.0},{:.0})", c[0], c[1], c[2])
					})
					.collect(),
				cells,
				ticks: (cells > 0).then(|| ticks.map(fmt).to_vec()),
				focus,
			}
		});
		let pressure = press.map(|_| Pressure {
			stops: (0..=4).map(|q| format!("rgba({},{},{},{:.3})", HAZE[0], HAZE[1], HAZE[2], haze(q as f64 / 4.))).collect(),
			note: "Competitor pressure, as a percentile among the cells in view.".to_owned(),
			levels: drawn.levels.map(|l| LEVELS.iter().zip(l).map(|(&q, v)| Level { q, value: fmt(v) }).collect()),
		});
		let shown = m.traded().zip(self.selection(&m));
		let competitors = shown.as_ref().filter(|_| self.dots).map(|(t, sel)| Competitors {
			in_view: (0..t.trade.pois.len()).filter(|&i| t.counts(sel, i) && self.scene.sees(&t.trade.pois[i].poi)).count(),
		});
		let ages = shown.as_ref().and_then(|(t, sel)| t.ages(sel, self.now_s));
		self.say(Legend {
			heat,
			pressure,
			competitors,
			ages,
			grid,
		})
	}

	/// The lattice at the reach onto the scene — each tile a pull starts from, its ring by its reuse and
	/// its badge by a pull's progress, and above level 0 the finer tiles kept — and what the legend
	/// says of it.
	fn lattice(&self, m: &Model) -> Option<Grid> {
		let s = &m.payload.sampling;
		let Some(reach) = self.reach.filter(|_| self.grid || self.pulling.is_some()) else {
			self.scene.grid("[]");
			return None;
		};
		let (roots, kept) = (s.roots(reach), s.kept(reach));
		let reuse: Option<Vec<usize>> = roots.iter().map(|r| r.held.as_ref().map(|h| reuse(h, self.older_s, self.now_s))).collect();
		let box_of = |t: &Bbox| [world_x(t.lon[0]), world_y(t.lat[1]), world_x(t.lon[1]), world_y(t.lat[0])];
		let mut nodes: Vec<serde_json::Value> = roots
			.iter()
			.enumerate()
			.map(|(n, node)| {
				let pulled = self
					.pulling
					.as_ref()
					.map(|p| p.iter().filter(|(t, ..)| node.tile.covers(t)).fold((0, 0), |(d, a), (_, done, asked)| (d + done, a + asked)))
					.filter(|(_, asked)| *asked > 0);
				let badge = pulled.map(|(done, asked)| {
					(
						format!("{done}/{asked}"),
						REUSE[if done == asked {
							0
						} else if done > 0 {
							1
						} else {
							2
						}],
					)
				});
				serde_json::json!({
					"x": world_x(node.at[1]), "y": world_y(node.at[0]),
					"t": self.grid.then(|| box_of(&node.tile)),
					"c": reuse.as_ref().map_or(UNASKED, |r| REUSE[r[n]]),
					"b": badge.as_ref().map(|b| &b.0), "bc": badge.as_ref().map(|b| b.1),
				})
			})
			.collect();
		if self.grid && reach.precision > 0 {
			nodes.extend(kept.iter().map(|k| serde_json::json!({ "t": box_of(&k.tile) })));
		}
		self.scene.grid(&serde_json::to_string(&nodes).expect("a Vec<Value> serialises"));
		self.grid.then(|| Grid {
			step_m: s.step_m / 2_f64.powi(i32::from(reach.precision)),
			tiles: kept.len(),
			cut: s.level(reach.precision).len() - kept.len(),
			reuse: reuse.as_ref().map(|r| [0, 1, 2].map(|k| r.iter().filter(|x| **x == k).count())),
			colors: REUSE.map(str::to_owned),
		})
	}

	/// The legend, unless it reads as the last one did.
	fn say(&mut self, legend: Legend) -> Vec<Event> {
		match self.legend.as_ref() == Some(&legend) {
			true => Vec::new(),
			false => {
				self.legend = Some(legend.clone());
				vec![Event::Legend(Box::new(legend))]
			}
		}
	}
}

/// A node's reuse: full, partial, none — an index into [`REUSE`].
fn reuse(h: &HeldOut, older_s: Option<f64>, now_s: f64) -> usize {
	let fresh = h.oldest_s.is_some_and(|at| older_s.is_none_or(|o| at as f64 >= now_s - o));
	match (h.held, fresh) {
		(0, _) => 2,
		(n, true) if n == h.asks => 0,
		_ => 1,
	}
}

/// A host's argument, through JSON as it is told back.
fn from_js<T: DeserializeOwned>(v: &JsValue, what: &str) -> Result<T, JsError> {
	let s = String::from(js_sys::JSON::stringify(v).map_err(|e| JsError::new(&format!("{what}: {e:?}")))?);
	serde_json::from_str(&s).map_err(|e| JsError::new(&format!("{what}({s}): {e}")))
}

/// Through JSON, so a `None` reaches the host as the `null` its type says.
fn js(v: &impl Serialize) -> JsValue {
	js_sys::JSON::parse(&serde_json::to_string(v).expect("what is told serialises")).expect("serde_json writes JSON")
}

/// `f` under the borrow, its events after it.
fn run(inner: &Rc<RefCell<Inner>>, f: impl FnOnce(&mut Inner) -> Vec<Event>) {
	let events = f(&mut inner.borrow_mut());
	emit(inner, events);
}

/// With no borrow held: the host's `emit` may call straight back in.
fn emit(inner: &Rc<RefCell<Inner>>, events: Vec<Event>) {
	let on = inner.borrow().emit.clone();
	for e in events {
		// through JSON, so a `None` reaches the host as the `null` its type says
		let e = js_sys::JSON::parse(&serde_json::to_string(&e).expect("what is told serialises")).expect("serde_json writes JSON");
		on.call1(&JsValue::NULL, &e).expect("the host's emit does not throw");
	}
}
