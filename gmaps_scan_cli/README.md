The binary `gmaps_scan`: the GUI, a rank scan, refit and cross-validate the ranking model,
reconnoitre a country. Its [`Held`](gmaps_scan::Held) is the queries cache (settings'
`queries_cache`, a sqlite file): every version of every answer bought, under its ask's `Key` and when it was fetched. A
study run in the GUI, or a scan run with `--buy`, is bought into it: its listings and places of the Via
the run names among settings' `listing` (`gmaps_scan_listing::Config`: Google Places, billed on
settings' `places_keys` in order, and DataForSEO and its account), a Maps pack scan's packs of whatever settings'
`pack` attaches (`gmaps_scan_pack::Config`: `dataforseo` and its account, or `browser` and a Chromium, a
profile dir and a proxy or `direct`); none assumed, and nothing else buys. A cache of a layout before
the key's is read only once `tmp/rekey_queries_cache.rs` rekeyed it.

```sh
gmaps_scan view     [-c <category>] --port <p> --site <dir> [-o] # the GUI; --spend-real-quota-i-am-human: a run asks nothing first, the panel pulls and refreshes
gmaps_scan scan <setup.json> [--buy --via <via>] [-o <read.json>] # rank a business over a grid; schema scan
gmaps_scan fit                                              # refit rank::COEF
gmaps_scan strength                                         # cross-validate the entrants
gmaps_scan take < <lines.jsonl>                             # keep answers another cache holds: {"key", "answer", "fetched_us", "node"} a line
gmaps_scan misc <country> <tally>                           # which towns are worth a study
gmaps_scan schema base
```

The studies are two axes' product — each area the work dir's definitions are over, under each setting
of each category they carry in its country — and every one of those definitions, each once. `view`
offers the same axes, the categories extended by none, and calls an area by its slug: two different
areas of one slug are refused.

It is the app the library is named for: its settings, their environment and the work dir are named
`gmaps_scan` (`build.rs`).
