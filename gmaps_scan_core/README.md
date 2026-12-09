What every crate of gmaps_scan and its hosts share, and the model the browser runs. No network, no
filesystem; wasm-safe.

- [`Definition`] — a study as its host defines it, an area and a category, addressed by
  [`Definition::id`]: the SHA-256 of its canonical form, which every work dir's `studies/` is keyed
  by and `a_study_keeps_its_address` pins. [`Ask`] is what a study or a scan lacks and its host buys — a listing of a term about an area, a
  place described, the Maps pack at a point ([`pack`]), or keyword data ([`keywords`]) — held under its
  [`Key`] and answered in this crate's forms ([`Listed`], [`Place`]) whoever answers it; [`Via`] who answers
  a run's listings and places; [`Country`] the countries a base is compiled in for, and the language a
  study there is asked in.
- [`Payload`] — the thin waist: everything a study evaluates to, for the overlay to read.
- [`model`] — what a page makes of a payload: the layers, the reports and the top-N sweep, all off the
  pressure the payload carries. One [`model::Selection`] (tiers, searches, kinds) says which marks are
  shown — the dots, the counts, the age histogram — and moves nothing else.

- [`scan`] — a scan's [`scan::Setup`], what it read ([`scan::Read`]) and every figure of it: the
  module's doc defines them, and the quadrants' judgment constants sit beside it.

- [`Reproject`] — EPSG:3035 <-> WGS84. Reference points are pinned in its tests; nothing downstream
  is trustworthy without them.
- [`CellId`] — `CRS3035RES{res}mN{north}E{east}`, one parser across resolutions, and the cell ring
  it implies.
- [`Grid`] — cells plus `IndexMap<String, Vec<f64>>` of whatever the source published. Sources fill
  it through [`Grid::push`], which fixes the column set from the first row and rejects any row that
  disagrees.
- [`Expr`] — the arithmetic a study writes in TOML, over those column names. The callable surface is
  `max`, `min`, `clamp`, `sqrt`, `pow` and nothing else.
- [`rank`] — five features off a business and a query, one Plackett–Luce likelihood over observed
  orderings, and [`rank::COEF`], which `gmaps_scan fit` regenerates. [`rank::Feats`] extracts,
  [`rank::Rank`] scores, and only the second one checks the coefficients: the fit has to be able to
  read features before it has any. No optimiser lives here: `gmaps_scan_rank` holds that, and this crate is wasm-safe because it does not.
