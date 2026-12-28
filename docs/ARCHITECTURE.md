# gmaps_scan

Where should a service business open, and where does one rank. An area and the country base under it describe the ground
and the statistical grid behind it; a category — one setting of a trade, which is one of Google's
categories, in a country — describes everything else: the Google categories and keywords its
competitors are found by, what each keyword is worth, what is never a competitor, and how demand
follows from whatever columns the grid publishes. The library builds the payload that answers it, and
the GUI here draws it through the overlay. A scan answers the second: where one business sits in
Google's ordering for a few terms, asked from every point of a grid around it (Scans, below).

The question is the input. Retargeting an area, a country or a category is an edit to one of those
documents, never to the code.

```
  a category · an area · bases/<CC>.toml ─── a Definition, addressed by its SHA-256
  a scan's Setup: whom, for what, over which grid ─── addressed by its SHA-256
                   │
   ┌───────────────┴───────────────────────────────────────────┐
   │ gmaps_scan_sources                    network, work dir   │
   │   GridSource ─ INSEE 200 m · GEOSTAT 1 km · ACS by BG     │
   │   lattice ─ where every search of a study is asked from   │
   │   poi, probe ─ the sweep and the probe, out of Held       │
   │   scan ─ what a scan lacks, and what it read              │
   │   Work { dir, since, Held }                               │
   └──────┬────────────────────────────────────┬───────────────┘
          │                                    │  the grid rolled up by commune
          │                    ┌───────────────┴───────────────────────────┐
          │                    │ gmaps_scan_misc                           │
          │                    │   what a cadastre draws, per commune      │
          │                    └───────────────────────────────────────────┘
   ┌──────┴────────────────────────────────────────────────────┐
   │ gmaps_scan_core                   no I/O, wasm-safe       │
   │   Definition · Category · Ask · Key · Via — the vocabulary│
   │   Reproject · CellId · Grid · Expr                        │
   │   rank — features, COEF, divisors                         │
   │   Payload — the whole thin waist                          │
   │   model — Selection, unmet, capture, share, top-N         │
   │   scan — Setup · Read: figures, rivals, quadrants, moves  │
   └───────┬─────────────────────────────────┬─────────────────┘
           │                                 │
   ┌───────┴────────────────────────┐  ┌─────┴──────────────────────────┐
   │ gmaps_scan                     │  │ gmaps_scan_overlay             │
   │   load · asks · build          │  │   Overlay · Scene · paint.js   │
   │   pressure, at build           │  │   (wasm)                       │
   │   bases compiled in            │  │                                │
   └───────┬──────────────┬─────────┘  └─────┬───────────────┬──────────┘
           │                                                 │
           │   ┌──────────────────────────────────────────┐  │
           ├──▶│ gmaps_scan_web                  the GUI  │◀─┘
           │   │   ssr: serve — the axes, one build apiece│
           │   │   hydrate: tabs · picker · pins · panel  │
           │   └──────────────────────┬───────────────────┘
   ┌───────┴──────────────────────────┴──────┐
   │ gmaps_scan_cli                          │   ┌─────────────────────────────────────────┐
   │   view · scan · fit · strength · misc   │──▶│ gmaps_scan_listing · _pack · _keywords  │
   │                                         │   │   · _ai, on _dataforseo's account       │
   │   Held: its queries cache (sqlite)      │   │   each answers its family of core asks, │
   │   run: a pull of a Via into it          │   │   of the providers its host's Config    │
   └───────┬─────────────────────────────────┘   │   alone names                           │
           │                                     └─────────────────────────────────────────┘
   ┌───────┴──────────────────────────┐
   │ gmaps_scan_rank                  │
   │   Corpus · Strategy · Strength   │
   │   Adam, k-fold, the league table │
   └──────────────────────────────────┘
```

A study is a `Definition` (`_core`): an area (a city by the grid's place code, framed by its Core,
its Hull or a radius about its town hall, or a point and a radius) and a category. The category drives
the billed half. The sweep searches its trade's name in the country's language and each of its
keywords, then each additional Google category's name. A competitor's tier is the first of those
whose search found it — the trade's, then each additional in order — unless Excluded drops it
first. Its weighted keywords are what every competitor is scored on, each relative to the trade's
name. Its demand is
what the grid means to it. A definition is addressed by its SHA-256, because an area or a category
can be redefined under the same name.

The category axis carries one extra point: none. The area's own base is already a study, the
identity of the pairing. `Payload::trade` is the one `Option` that says so, and everything behind it
is everything that is billed. A city can therefore be looked at before anything is bought for it.

The CLI's commands hold two axes, both read off the definitions under the work dir's `studies/`: a
category is each setting of a trade a host studied, told apart by `Category::id`, and a location is
each area a host studied, called by its slug, and by its id too where a slug was redefined. What a
study is *called* — `<trade>·<CC>·<slug>` — is the definition's.

## The line between baked and live

`build` evaluates a study into the `Payload` a page fetches: the demand model, every configured
layer, each competitor's weight, what the probe observed of it node by node, and every cell's
competitor pressure. The page derives the rest by arithmetic over it — underserved demand once per
model; one competitor's share of the cells, a site's capture score and the top-N sweep when asked —
at the payload's own λ and tier weights. What a control moves is the view: which layer is on, and
which marks are shown (one `Selection` over tiers, searches and kinds: the dots, the counts, the
ages).

Pressure is one private function of the library, over the grid and the weighted competitors. The
page reads `Trade::pressure`, and everything that needs pressure reads that one array, so a share of
a cell is of the pressure painted on it.

`rank` scores every competitor once in `build`. The scoring function reaches wasm for two passes of
arithmetic: `Model::try_new` rescores the competitors, which checks the payload against the linked
`rank::COEF` and splits each score by search for its mark, and the what-if scores one business that
does not exist yet.

Where a fitted model *comes from* never reaches wasm at all. `gmaps_scan_rank` holds
the optimiser, the entrants and the cross-validation, and is linked only by a host that fits: an
entrant may carry whatever it needs without that landing in the browser.

Both sides are Rust. `gmaps_scan_core` is wasm-safe and holds the model, so the same code that
`cargo t` pins against a fixture is the code the browser runs.

## The library and its hosts

A host links the library (`load`, `asks`, `build`), `_core` for the vocabulary and the overlay, from
one pin. `Model::try_new` checks a payload's weights against the `rank::COEF` it was linked with, so
that pin is what makes builder and renderer one model. Nothing placement links depends on a host. The
CLI is this repo's host: what training needs — the grids, the sources, `probe`'s plan, `fit`,
`strength` — and the GUI a fit is judged by.

## Two visual axes

The heat is one layer at a time on a warm sequential ramp. Competitor pressure is never one of
those layers: it is a field of its own — a blue haze rising with the pressure's percentile, and
iso-lines at its 50th, 75th and 90th — drawn over whatever heat is on, so where people are and where
competitors already reach read at once. Blue is the field's alone; no heat ramp and no category
colour comes near it.

Both scales are relative to the cells in view. A city zoomed into is read against itself, and the
legend's ticks move with the view.

## Held, and a pull

The library fetches no billed answer. A listing of Google's — a term about a tile or near a searcher, in a
language — is an `Ask`, and what was answered for it is whatever the host's `Held` returns under its
`Key`, with when it was fetched; the CLI's reads its queries cache. Public archives are placement's own,
under the work dir.

Every listing of a study is asked from the nodes of a sampling lattice (`_sources::lattice`): the
sweep lists the square tile around a node, the probe stands on the node, near it over the tile's area
as a circle. The step is read off population, so a tile holds about `PEOPLE_PER_NODE` people and its
listing mostly ends within a pull's depth; whoever ranks under the depth in a full tile is not on the
map until a finer precision lists its quadrants. An area's frame only picks the tiles that meet it: the
cells and competitors a study draws are those its tiles cover, all of what it buys. A city's lattice is
the city's own — its origin the town hall, as the commune list places it, its step off everyone in its
Core — whatever covers it, so every study of that city asks the same tiles and reuses what any of them bought. A point's lattice
is its own and shared by nothing. A step is a pull's (`Reach::precision`), never an area's.

Each listing is kept beside the node it was asked from (where, its step, its step before rounding), not
in its key. A node within a twentieth of a step of a held one is that one, and a lattice whose unrounded
step is within a twentieth of that of the held node nearest its origin takes its step, so a new grid
vintage asks what the old one bought. How far a listing was read and how fully it describes its places
are in its answer, not its key: a held listing serves every ask it covers — read as deep or to its end,
described where a description is asked — and one asked again is a version beside it, the latest serving.

A pull is its host's, at a `Reach` it chooses and no definition carries: a depth, the places each sweep
listing is read to (20 to 100 by 20; whoever answers refuses one it cannot read when quoted), a
precision p, its lattice's step × 2^-p (none: 0), and a cut: a tile of level p whose demand is under
that share of the mean of the others' is not asked, and the rest are read again until none is. The
demand is the category's, so one without it cuts nothing; a build reads what is held whatever was cut. The tiles of level p nest in level 0's, which is the
lattice above, bit for bit:

```
level -1: 2 × 2 tiles of level 0, edges on theirs      a listing of a tile, as held:
level  0: the lattice                                    ended (nothing behind it)       → answers every tile under it
level +1: a tile's quadrants                             cut short (more behind it)      → refined, to level p
                                                         none, or shallower than a pull  → asked, to its depth
```

Whether more is behind a listing is whoever answered it's to say, never a count's. A pull at p ≥ 0 starts
from level 0 and refines only where a listing was cut short; at p < 0 from level p, unless every tile
under one is held. `build` reads every level held, whatever the reach: the competitors are what any of it
found, and an ordering only one as Google handed it back. The probe stands on level 0 alone, 20 deep,
ids only.

The host calls `asks` — what the study lacks next — buys those, and asks again, since whether a quadrant
is behind one is known only once it is answered; once none is lacking it calls `build`. `filing` is how
a category files what is held — each tier's competitors, what Excluded drops — and what a pull lacks: a
host previews a definition with it, and keeps none. `quote` is what it comes to, in listings: this
round's, which are certain; the most it can, every tile to the precision; and between them what is
expected, what is held as it was answered and each root nothing is held of at the mean of those that
are. Placement never counts a purchase.

**Who answers is a run's, and no part of what is held.** A `Via` — Google Places or DataForSEO — answers a run's
listings and places; a person picks it per run, among those its host configured, and a quote is in each
one's units (Places requests, DataForSEO tasks), `gmaps_scan_listing` saying how many an ask spends at
most. A place's id is one namespace whoever answered (Places' id, which Maps shares; else `cid:`). A
refusal is a sentence: the provider's own words go to its host's terminal, and a spent Places key is a
refusal of its own, which a host with other keys sits out. What that costs:
- a study pulled over both reads both. A listing's own words say whose it is (`Listed::by_maps`): only Maps
  names a profile's category;
- a DataForSEO listing of a tile is Maps' list for a viewport, at the zoom whose measured viewport holds
  the tile, cut to the tile: what Maps lists past its depth in that viewport is behind it;
- a host that charges for listings prices each Via's units by hand.

A study run in the CLI's GUI is the CLI's pull of its whole `Definition`, of the Via picked among
settings' `listing` (Google Places, where it is one, until another is; on settings' `places_keys`), at the reach the GUI picks, settings'
`depth`, `precision` and `cut` until it does (precision none: the lattice's own step), drawing the lattice at it
out of the payload's tiles of every level and their demand. It buys what the cache
lacks, and asks again of what it holds: what is older than the GUI says, or nothing. The rounds are
`Study::pull`'s; a host's `pull::Shopper` pays for each ask and ends a pull short when its money runs out. It
tells each round and each listing of it answered as it goes (`pull::Told`), by the tile of the node (`Ask::node`)
it is asked from; `pull::Progress` is what a host makes of that, so a map shows a pull tile by tile while it runs. A refusal's sentence is the map's notice.

`Work::since` is the pull's: an answer fetched before it is lacking. A refresh's is a window back from
when it starts, so what a stopped one paid for is served to a retry within it.

A fit reads what is held and nothing else — no study, no area, no grid:

```text
Held::every ─▶ harvest ─▶ Evidence ─────────────▶ Corpus ─────────────▶ Fit · League
               each off    orderings, and every    choice sets, each     one loss
               its key     description, dated      place as it was then
```

A place is described by the answer nearest in time to the ordering: later reviews are what a rank brought.
Google Maps' own list and the Places API's are read as one ranking under two noises: one model is fitted to
both and one number picks it, Maps' orderings, which a customer sees, counting double.

The CLI's axes are the definitions every `asks` and `build` keeps under
`studies/<id>.json`. Its name is its bytes' SHA-256, which tells a definition of another
format, whole and named as passed over, from a corrupt one, an error.

## Postal codes

France files each commune under one or more postal codes and publishes no outline of a code.
`Study::postal` files a study's cells by their commune's codes: a code is drawn as the union of every
commune the commune list (geo.api.gouv.fr, a public archive under the work dir) files under it, their
shared edges cancelled — exact because that list's neighbours share their borders vertex for vertex —
and holds the demand its cells put in them, a commune's shared equally among its codes. A cell whose
commune the list no longer holds (a merger since the grid's vintage) is said unplaced, never guessed
into a code.

## Scans

A scan is a `scan::Setup`: the business followed (none for "this area", which ranks rivals alone), the
terms, a square n × n or rings about a centre, the spacing between points, the points left off, the
depth an ordering is read to, the language its terms are written in, and the source. Every point hands
back the whole ordering, so a scan
of ours ranks every rival on it too. The figures — ARP, ATRP, SoLV, found in — are defined once, on
`_core::scan`, and every host shows those.

**The source is an enum, and every scan names its own.** `Listing` lists near the point, over the area
the point stands for, of the Via a run names: ids only, as the probe asks, so a fit harvests a scan's
answers as it does the probe's. Its ordering is a listing's, not the local pack (What a map like this
cannot know). `MapsPack` asks Maps' own listing centred on the point, at a zoom and
device: its organic order, ads left out, one ask to the depth, each place described in it,
so it asks no details. `Answers` asks an AI engine each term as a searcher's prompt (`core::ai`) and reads
who its answer names, in order, as the cell's ordering: so every figure keeps its meaning (found in is named
in, SoLV named among the first three), and `Answer.cited` keeps the sources it gives. An engine that takes no
point is asked of a country, from a setup of one point (`Shape::Rings { rings: 0 }`). Who it names is read
for the target and the setup's rivals, by name and site, and for whom the engine itself names; anyone else
is in no order (`core::ai`'s doc says what that misreads). Scans of two sources are never read as one;
`Read::agreement` measures how far they agree on one grid (Spearman's ρ per term).

**The Maps pack is asked of whoever the host attached, and nothing here can tell who.** `MapsPack`
asks a `core::pack::PackAt` — the term, the point, the zoom, the device, the language, the depth:
everything a pack depends on — and reads the answer as a `core::pack::Pack`, Maps' organic places in its
order, ads left out, Places' ids else `cid:`. `gmaps_scan_pack` answers it, from DataForSEO or from a
headless Chromium of its own reading Maps (its own profile and proxy, one ask at a time); its host's
`Config` is the one place either is named, and none is assumed. Keyword data — what Google Ads relates to
some keywords, and their monthly volumes — is no Maps data: `gmaps_scan_keywords` answers a
`core::keywords::Ask` for a host that asks it, of the same shape and sharing nothing with the pack, and
`gmaps_scan_ai` a `core::ai::Ask`; `gmaps_scan_dataforseo` is the one DataForSEO account all of them ask
on. Their refusals are `core::ask::Refused`'s two: `Ask` (this ask alone, asked again on a resume) and `Run`
(nothing more until a person fixes it: an account, a balance, Google's walls, the browser). An answer is
held under its ask, so a host switching source invalidates and duplicates nothing it holds; what was held
under a source's own request is rekeyed once, when its cache opens (a pack's; keyword data asked at a point is
not an ask of a country, and stays unread). What that costs:
- a scan resumed after its host switched source reads orderings of both, and nothing says which answered
  which cell: two sources rank differently (personalisation, viewport, Maps' limited view);
- the depth is in the key: an ask to 20 does not read a held answer to 100;
- a host that charges for packs re-prices them by hand when it switches source.

**A scan is a pull.** It reads only what was answered since it began (`Work::since`), so it asks every
search again and its host keeps the answer as a new version; a run that stops resumes from the same
start and buys only what it lacks. A listing held shallower than its depth, and cut short, is asked again
to it. A place a listing described is described by it; one it only names is asked once, whenever: what a
rival's card reads.

**A scan's point steers no lattice.** Its listing is asked from no node, so `Held::nodes`, which a
lattice snaps its nodes and step to, never returns it.

## Invariants

- **Reprojection is exact or the build fails.** A silently shifted grid is the one bug that looks
  fine and is entirely wrong. Reference points are pinned in `gmaps_scan_core::proj`.
- **No fallbacks on missing or malformed data.** A cell that will not parse is an error, never a
  zero. Imputed-versus-observed provenance survives to the map.
- **Config defines the model; code defines the mechanism.** Anything a study would want to vary
  belongs in its category or its base. Anything two studies share belongs in Rust. How Google ranks
  is the same mechanism for a plumber and a detailer, so the reviews→prominence curve and the
  catchment its distance term implies are fitted constants in `core::rank`, and the probe's sample
  is the tool's; what the category says is which queries it cares about and what each is worth.
- **A category may not name an area, and an area may not name a trade.** They are the two axes of a
  product, and a quantity that needs both is a quantity neither document can state honestly: it
  belongs in Rust, derived, or in the tool's own settings. The lattice's step and bias radius are
  there for exactly this reason. The alternative
  is the same knob written out per pairing, drifting apart silently.
- **Demand is the category's word.** Its demand is what it says the grid means to it. Without one
  there is no demand surface, and nothing stands in for it: the demand layers are absent and what
  reads a demand value — underserved demand, capture, the site sweep — is not offered; the competitors and their pressure still are. Population is not demand.
- **Pressure is computed here, in the background, never in a page.** One private function of the
  library computes it, in `build`, on its host's blocking thread; nothing wasm links can. What
  computes it may be a model no page can afford to run.
- **A fitted quantity is refitted, never hand-edited.** `rank::COEF` is the output of a host's
  fit over every ordering its `Held` holds, and `rank::LAMBDA_M` what it
  implies. Nudging a coefficient because the map looks wrong turns a measurement back into the
  guess it replaced.
- **A model earns the map out of sample.** `gmaps_scan strength` cross-validates every
  entrant over the same orderings, held out by the ground each was asked from, and refuses the table
  unless the fit beats counting every competitor the same by more than resampling that ground moves it. An in-sample likelihood cannot tell
  a fitted weight from a memorised one, and a memorised one paints a map that looks decided.
- **Only a pull spends.** A listing, a place or a pack is bought by a pull a person pressed for — a
  study's, or a scan's — of the Via a person chose, unasked only under `--spend-real-quota-i-am-human`; a
  build, `fit` and `strength` read only what is held. A study that cannot be built out of that says so
  and opens on the rest.
- **A billed answer is bought once, and never lost.** One asked again is kept beside the last: what changed
  between two is evidence no later ask can buy. Billed answers are kept in the CLI's queries cache, outside the
  work dir, since they were paid for. Bulk archives are free and cache in the work dir alone — the INSEE
  archive is ~87 MB. A 200 that is a refusal is never kept: it would answer for its request.
- **Nothing in that cache expires.** An answer older than its kind's configured age is served anyway,
  and its age rides onto the map beside the imputed flag. What is billed is the scarce side, and
  refetching spends it to learn what is mostly the same thing; a pull is the only thing that re-asks.
  Age is a caption, never a trigger.
- **A cache key covers everything its answer depends on but how far a listing was read and how fully
  it describes**, so a changed input is a different file rather than a stale one and nothing needs
  invalidating; those two the answer says itself, and it serves every ask it covers. An answer is keyed
  on the ground it is
  about — a node of a lattice — never on the area that asked, so every study of a city shares it. A derived answer is cached only where it is
  reproducible from what is kept: the grid's shards keep the archive's own rows and re-parses them,
  because caching the floats would need a round-trip no text format gives.
- **What a pull lacks is named, never guessed at.** No provider says what is left to spend — a Places
  key's project quota, a DataForSEO balance — so placement does not count one: it names the listings a
  study lacks, and the provider's refusal is what says it is spent.

## Sources are an enum

The set of statistical sources is closed and known at compile time, so `GridSource` is an enum
matched on, not a trait implemented. Adding a country adds a variant and a row to the table
it matches on.

What the sources disagree about is which columns exist, so a grid carries columns discovered from
its archive rather than a struct per country. Expressions name those columns, and an expression
naming one that does not exist fails against the source's own column list before a single POI call
is made.

## What a map like this cannot know

These are not caveats about the implementation. They are the distance between the model and the
decision, and they are the difference between a map that informs one and a map that launders a
guess into authority.
- **Motorisation is estimated, not measured**, in France. No 200 m source publishes households-with-a-car;
  INSEE has it only at IRIS level. `bases/FR.toml` infers it from the house/flat split
  (`men_mais × 1.55 + men_coll × 0.85`) as a base layer, and a detailing category's demand reads
  it. Directionally right, not a measurement.
- **Most fine-grained cells are modelled.** ~80 % of INSEE 200 m cells have fewer than 11 fiscal
  households, so their values are imputed. The flag is carried through to the map and the "hide
  imputed cells" control exists for it. Trust dense cells, distrust isolated rural ones.
- **A US cell is its block group spread evenly.** The ACS publishes by block group (600–3,000
  people); each one's counts go to the 200 m cells under its outline by area, so a park inside one
  holds people. A populated group the Bureau left without an income takes its county's per person,
  and its cells carry the imputed flag.
- **Residential demand only.** No traffic counts, no workplace population, no rent or premises
  availability. For a walk-in bay, passing traffic matters as much as who lives nearby.
- **A competitor sits at its registered address**, which understates a mobile operator's reach.
- **A tier is which listing found a competitor.** A shop is filed under the first of the category's
  listings that returned it: one that only an additional category's name listing surfaced counts at
  that category's weight, whatever it is or says it is.
- **A place's kind is its describer's.** Places describes a Places type, of which Table A has a few
  hundred, with no cleaning, detailing or handyman type among them, and many competitors carry none;
  DataForSEO describes the Business Profile category Maps shows. Excluded names either, each reaching
  only places described in its vocabulary. The category list in the map panel shows kinds beside the
  tiers as evidence; nothing tiers by them.
- **Every constant in a category is a guess with a sane magnitude**, not a fitted value. They are in
  the category so they can be argued with. Competitor weight is the exception: it comes out of
  `rank`, and the three things below are what that estimate cannot settle.
- **Reviews cause rank and rank causes reviews.** A shop ranks well and is therefore seen, clicked
  and reviewed. The coefficient is co-movement, not causation, so the what-if reads "reviews
  associated with that rank" and never "reviews needed".
- **A listing's ordering is not the local pack** a customer sees in Maps. It correlates with it; Places'
  is a different list, from a different endpoint, with no personalisation and no map viewport, and
  DataForSEO's is Maps' list for a viewport no customer chose. The coverage layers draw that ordering —
  modelled as a share, or as the probe observed it — so a blue field is a claim about a listing, not
  about what a customer is shown.
- **Name relevance is observed after Google's own filter.** These results came back *because* they
  matched the query, so the variation among them is compressed and the name coefficient rests on the
  businesses that sat at the censoring boundary.
