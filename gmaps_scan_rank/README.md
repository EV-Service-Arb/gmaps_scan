Where fitted ranking models come from, and how they are made to compete.

`gmaps_scan_core::rank` is the fitted model everyone reads: wasm-safe, no optimiser.
This crate is the other half — the optimiser, the entrants, and the held-out loss that tells them
apart. The split is what keeps an entrant's dependencies off the crate the browser links.

- [`Corpus`] — the orderings held, turned into choice sets. A search returned some businesses
  and not others, and the ones it did not return are what identify anything at all; who *could* have
  been returned is decided here, once, for every entrant.
- [`Ordering`] — one of those choice sets, handed out as whole places. A strategy that cannot
  choose its own features is a coefficient set wearing a trait. [`Ordering::loss`] is the one likelihood
  every fit and the table read, a share of what chance loses, with its derivative by score.
- [`Strength`] / [`Strategy`] — the entrant interface. A [`Strength`] scores a whole ordering at once, so
  a model may read a business against its rivals. `fit` returns a fresh one rather than
  mutating the entrant, so fold independence is structural.
- [`Linear`] — the ladder that ships: `FLAT`, `REVIEWS`, `FITTED`, and one leave-one-feature-out per
  feature. All one impl over Adam's `on` mask.
- [`League`] — k-fold cross-validation, split by the ground each was asked from
  so no competitor set crosses a fold boundary, and the table it prints.
- [`fit`] — the Adam loop behind `gmaps_scan fit`, which produces the constant
  `core::rank::COEF` is pasted from. [`League`] produces the argument for which constant.
