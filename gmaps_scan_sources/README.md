Everything that reaches the network, and the work dir. [`GridSource`] is a closed enum; adding a country means adding a
variant and a row to the table it matches on, not a trait implementation.

- [`grid::load`] returns a [`gmaps_scan_core::Grid`] whose columns are whatever the chosen archive
  publishes. The bbox filter reads the cell corner out of the id, so only surviving cells are ever
  reprojected.
- [`lattice::ground`] is where a study stands: the circle it frames and the [`Lattice`] its listings
  are asked from, out of the grid alone, so every host derives the same one. [`grid::city`],
  [`grid::place_at`] and [`grid::communes`] read a city by the source's own place codes.
- [`poi::cached`] lists each term of each node's tile and returns a category's competitors, each in the
  tier of the first listing that found it ([`poi::queries`]), every [`Ranking`] those listings handed back,
  and the listings it lacks (`asks`), and what each node holds, out of what the work dir's [`Held`] holds:
  nothing here fetches a listing. A held listing serves every ask it covers: read as deep or to its end,
  described where a description is asked.
- [`probe::plan`] is the request plan and is pure, so a cache lookup reads it without a key;
  [`probe::cached`] reads what of it was ever answered. A [`Ranking`] carries where it was asked from,
  which is what says who could have been returned — and, for a tile, that nobody was standing in it.
- [`scan::asks`] is what a run of a scan buys next, [`scan::read`] what it holds since it began.
- [`Work`] is the work dir, the host's [`Held`], `since`, and the policy: how old an answer of
  each [`work::Kind`] may get before it is reported as old. Bulk archives
  download once; anything computed out of them is kept under a key its own inputs decide — the grid
  shards are one. Nothing expires and nothing here refuses: [`Work::age`] reports how old an answer
  is, and a pull is the only thing that asks again.
