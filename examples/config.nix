#:schema gmaps_optimal_placement.module.nix
let
  # one without a billing export is used by nothing of ours (conductor's docs/spec/google.md)
  accounts = builtins.filter (a: a.export != null) (import ~/s/ev/sa/conductor/nix/google.nix).accounts;
  providing = slot: builtins.filter (a: a.provides ? ${slot}) accounts;
in
{
  age = {
    communes = "1y";
    inventory = "1w";
    ordering = "1y";
  };
  depth = 60;
  cut = 15; # percent of the other tiles' mean demand a run's tile is not asked under
  # who may answer a run's listings and places, the run naming one
  listing = {
    places.origin = "https://places.googleapis.com";
    dataforseo = {
      login = builtins.getEnv "DATAFORSEO_LOGIN";
      password = builtins.getEnv "DATAFORSEO_PASSWORD";
      origin = "https://api.dataforseo.com";
    };
  };
  maps_key = (builtins.head (providing "browser")).provides.browser.key;
  places_keys = map (a: { inherit (a) name; inherit (a.provides.places) key; }) (providing "places"); # asked in this order
  queries_cache = "/home/v/.local/share/gmaps_optimal_placement/queries.db";
}
