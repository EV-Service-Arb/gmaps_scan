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
