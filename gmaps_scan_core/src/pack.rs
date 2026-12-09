//! The Maps pack at a point: the places Google Maps lists for a term there. Who answers is the host's
//! choice, made where it attaches `gmaps_scan_pack`, and never part of what is asked: an answer is keyed by
//! its [`PackAt`] and held as a [`Pack`], whoever gave it.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scan::{Device, Place};

/// Everything a pack depends on, and nothing about who answers it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PackAt {
	pub term: String,
	/// [lat, lon], Maps centred on it.
	pub at: [f64; 2],
	pub zoom: u8,
	pub device: Device,
	/// ISO 639-1, as the term is written.
	pub language: String,
	/// How far down the list is read.
	pub depth: u8,
}

/// A Maps pack: the organic places, ads left out, in Maps' order, each as the listing describes it. Its
/// ids are Places' where Maps gives one, else `cid:` and Google's CID.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pack {
	pub places: Vec<Place>,
}
