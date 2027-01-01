# gmaps_scan
![Minimum Supported Rust Version](https://img.shields.io/badge/nightly-2026--06--29+-ab6000.svg)
![Newest Supported Nightly](https://img.shields.io/badge/nightly-2026--07--14-ab6000.svg)
![Lines Of Code](https://img.shields.io/endpoint?url=https://gist.githubusercontent.com/valeratrades/b48e6f02c61942200e7d1e3eeabf9bcb/raw/gmaps_scan-loc.json)
![Build time](https://img.shields.io/endpoint?url=https://gist.githubusercontent.com/valeratrades/b48e6f02c61942200e7d1e3eeabf9bcb/raw/gmaps_scan-build.json)
![Test time](https://img.shields.io/endpoint?url=https://gist.githubusercontent.com/valeratrades/b48e6f02c61942200e7d1e3eeabf9bcb/raw/gmaps_scan-test.json)
<br>
[![errors](https://img.shields.io/endpoint?url=https://gist.githubusercontent.com/valeratrades/b48e6f02c61942200e7d1e3eeabf9bcb/raw/gmaps_scan-errors.json)](https://github.com/EV-Service-Arb/gmaps_scan/actions/workflows/errors.yml?query=branch%3Amain)
[![warnings](https://img.shields.io/endpoint?url=https://gist.githubusercontent.com/valeratrades/b48e6f02c61942200e7d1e3eeabf9bcb/raw/gmaps_scan-warnings.json)](https://github.com/EV-Service-Arb/gmaps_scan/actions/workflows/warnings.yml?query=branch%3Amain)

Where should a service business open?

A study is a category over an area. The area — a city's outline or a circle, over a country's base —
gives the statistical grid behind it; the category, a trade set up in a country, gives
the Google categories and keywords its competitors are found and scored by, and how demand follows
from the columns the grid publishes. `gmaps_scan` paints that demand under the
competitors already on the ground: a library, and a GUI that opens its studies and buys what they
lack of Google Places. How much any one competitor
counts is fitted, not guessed: `gmaps_scan fit` estimates what Google's ordering
rewards, over the orderings the queries cache already holds. `gmaps_scan
strength` is what says that estimate is worth painting: every candidate model cross-validated over
the same orderings, and a refusal if counting every competitor the same does as well.

The question is the input: another city is another area, another trade another category, and
neither is an edit to the code. An area on its own is a study too — the grid, and nothing a category
decides — and it is the one the Google Maps quota is not spent on.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the invariants, and
[examples/](examples) for what a study is read from.
<!-- markdownlint-disable -->
<details>
<summary>
<h2>Installation</h2>
</summary>

```sh
cargo install --path gmaps_scan
```


</details>
<!-- markdownlint-restore -->

## Usage
```sh
# Every answer bought is kept in one sqlite file.
#   queries_cache = "<path>";
# Who may answer a run's listings, the run naming one: Google Places (billed on places_keys, in order,
# a spent one sitting out until its window rolls over), DataForSEO.
#   listing = { places = { origin = "https://places.googleapis.com"; }; dataforseo = { login = "..."; password = "..."; origin = "https://api.dataforseo.com"; }; };
#   places_keys = [ { name = "..."; key = "..."; } ];
# The GUI draws on Google Maps.
#   maps_key = "...";
# How far a run reaches until the GUI says otherwise: places per listing (20 to 100 by 20), and the
# lattice's step × 2^-precision (-2..2; unset: 0), refined only where a listing was cut short.
#   depth = 40;
#   precision = 1;
# What answers a Maps pack scan: DataForSEO, or a headless Chromium of the tool's own; nothing is assumed.
#   pack = { browser = { chromium = "<chrome-headless-shell>"; profile = "<dir>"; proxy = "direct"; }; };

# Rank a business at every point of a grid around it, for a few terms: what the scan holds, and with
# --buy what it lacks bought of --via. A setup is JSON, as `gmaps_scan schema scan` describes it.
gmaps_scan scan setup.json --buy --via data_for_seo -o read.json

# Refit the ranking model over every ordering the queries cache holds, and check it is worth painting.
gmaps_scan fit
gmaps_scan strength

# Keep answers another queries cache holds, so none is bought twice.
gmaps_scan take < answers.jsonl

# Show the schema of a country's base.
gmaps_scan schema base

# Find the towns in a country that are worth a study. Count what a cadastre draws, per commune, and
# divide by a column of the grid. Towns below the floor are not counted, and not downloaded.
gmaps_scan misc france pool --per ind --floor 2000
```

From a checkout, the GUI on 127.0.0.1:52850: pick a category and a location side by side, `t` for
another as a tab, `f` to find an open one; the panel's Pull buys what the study lacks, of whoever it names, at the radius, depth, step and cut beside it. Right-click the map for a pin and its report.

```sh
nix run .#dev                # every location under every category the work dir carries
nix run .#dev -- -c gcid:plumber
nix run .#dev -- --spend-real-quota-i-am-human # the panel pulls what is lacking, refreshes what is old, asking nothing first
nix run .#dev -- --open      # in the browser: closing it there ends the server, ^C closes it there
nix run .#study              # the same, beside the pages listed in ~/.config/gmaps_scan/study_pages, a URL a line
nix run .#help
```

## Sources

| `grid.source` | Area | Cell | Publishes |
|---|---|---|---|
| `insee_filosofi_200m` | France | 200 m | households, housing type, standard of living |
| `geostat_1km` | EU | 1 km | census counts by age, sex, employment, origin |

## Expressions

`column`, `layer` and the category's demand are arithmetic over the column names the chosen
source publishes, plus `max`, `min`, `clamp`, `sqrt` and `pow`. A name that does not exist is an
error at load, against the source's own column list.


<br>

#### Dev links
- <sup><a href="./docs/ARCHITECTURE.md">architecture</a></sup>
- <sup><a href="https://github.com/EV-Main/.github/blob/main/code/STYLE.md">style</a></sup>
- <sup><a href="https://github.com/EV-Main/.github/tree/main/code/conventions">conventions</a></sup>
- <sup><a href="https://github.com/EV-Main/.github/blob/main/code/conventions/git">contributing</a></sup>

#### License

<sup>
	Licensed under <a href="LICENSE">Blue Oak 1.0.0</a>
</sup>

<br>

<sub>
	Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in this crate by you, as defined in the Apache-2.0 license, shall
be licensed as above, without any additional terms or conditions.
</sub>

