//! A rank scan for the page: its points while it is set up, and its figures once read — the code
//! its host reads them with, so the page and the host never disagree on a figure.
use gmaps_scan_core::scan::{Rank, Read, Setup};
use wasm_bindgen::prelude::*;

use crate::js;

/// A setup, checked.
#[wasm_bindgen]
pub struct ScanSetup(Setup);
#[wasm_bindgen]
impl ScanSetup {
	/// `setup` is a `Setup`'s JSON; one a scan could not be asked with is refused with why.
	#[wasm_bindgen(constructor)]
	pub fn try_new(setup: &str) -> Result<ScanSetup, JsError> {
		let s: Setup = serde_json::from_str(setup).map_err(|e| JsError::new(&format!("not a scan's setup: {e}")))?;
		s.check().map_err(|e| JsError::new(&e.to_string()))?;
		Ok(Self(s))
	}

	/// Every point, those off included, as [lat, lng] pairs one after the other.
	pub fn points(&self) -> Vec<f64> {
		self.0.points().iter().flat_map(|p| p.at).collect()
	}

	/// The searches a run asks: the first pages, and at most.
	#[wasm_bindgen(unchecked_return_type = "Searches")]
	pub fn searches(&self) -> JsValue {
		js(&self.0.searches())
	}

	/// What makes two scans comparable point by point.
	pub fn id(&self) -> String {
		self.0.id()
	}
}

/// A scan as held.
#[wasm_bindgen]
pub struct ScanRead(Read);
#[wasm_bindgen]
impl ScanRead {
	#[wasm_bindgen(constructor)]
	pub fn try_new(read: &str) -> Result<ScanRead, JsError> {
		let r: Read = serde_json::from_str(read).map_err(|e| JsError::new(&format!("not a scan read: {e}")))?;
		Ok(Self(r))
	}

	/// `id`'s place at each point for `term`: a rank, `"Past"` (not within the depth), or null where the
	/// point is off or unanswered.
	#[wasm_bindgen(unchecked_return_type = "(Rank | null)[]")]
	pub fn ranks(&self, id: &str, term: usize) -> JsValue {
		js(&(0..self.0.setup.n()).map(|p| self.0.rank(id, term, p)).collect::<Vec<Option<Rank>>>())
	}

	/// `id`'s figures over `terms` at `points`, every point asked without them.
	#[wasm_bindgen(unchecked_return_type = "Figures")]
	pub fn figures(&self, id: &str, terms: Vec<usize>, points: Option<Vec<usize>>) -> JsValue {
		js(&self.0.figures(id, &terms, &points.unwrap_or_else(|| self.0.asked())))
	}

	/// Every rival with its figures, most SoLV first.
	#[wasm_bindgen(unchecked_return_type = "[string, Figures][]")]
	pub fn rivals(&self, terms: Vec<usize>) -> JsValue {
		js(&self.0.rivals(&terms))
	}

	/// `id` by quadrant; `pressure`, a study's percentile per point, when one covers them.
	#[wasm_bindgen(unchecked_return_type = "Quadrant[]")]
	pub fn quadrants(&self, id: &str, terms: Vec<usize>, pressure: Option<Vec<f64>>) -> JsValue {
		js(&self.0.quadrants(id, &terms, pressure.as_deref()))
	}

	/// Per term both ask, how far `other`'s orderings agree with these for `id`; refused, with why,
	/// between setups whose points are not one another's.
	#[wasm_bindgen(unchecked_return_type = "Agreement[]")]
	pub fn agreement(&self, other: &ScanRead, id: &str) -> Result<JsValue, JsError> {
		self.0.agreement(&other.0, id).map(|a| js(&a)).map_err(|e| JsError::new(&e.to_string()))
	}

	/// What `id` is called, where the scan knows.
	pub fn label(&self, id: &str) -> Option<String> {
		self.0.label(id)
	}

	/// The cells of `terms` citing `id`'s site; null where it is not one an answer is read for.
	pub fn cited_in(&self, id: &str, terms: Vec<usize>) -> Option<usize> {
		self.0.cited_in(id, &terms)
	}

	/// Every host the answers of `terms` cite, most cells first.
	#[wasm_bindgen(unchecked_return_type = "Cited[]")]
	pub fn sources(&self, terms: Vec<usize>) -> JsValue {
		js(&self.0.sources(&terms))
	}

	/// Per point, how many places `id` rose for `term` since `then`; refused, with why, between setups
	/// whose points are not one another's.
	#[wasm_bindgen(unchecked_return_type = "(number | null)[]")]
	pub fn moved(&self, then: &ScanRead, id: &str, term: &str) -> Result<JsValue, JsError> {
		self.0.moved(&then.0, id, term).map(|m| js(&m)).map_err(|e| JsError::new(&e.to_string()))
	}
}
