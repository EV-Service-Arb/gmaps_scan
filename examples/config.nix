#:schema gmaps_optimal_placement.module.nix
{
  age = {
    communes = "1y";
    inventory = "1w";
    ordering = "1y";
  };
  depth = 60;
  # who may answer a run's listings and places, the run naming one
  listing = {
    places.origin = "https://places.googleapis.com";
    dataforseo = {
      login = builtins.getEnv "DATAFORSEO_LOGIN";
      password = builtins.getEnv "DATAFORSEO_PASSWORD";
      origin = "https://api.dataforseo.com";
    };
  };
  maps_key = { env = "GOOGLE_MAPS_BROWSER_KEY_EVINVEST"; }; # evinvest: the account billing is open on, as is places_key
  places_key = { env = "GOOGLE_MAPS_KEY_EVINVEST"; }; # what Google Places answers is billed on
  queries_cache = "/home/v/.local/share/gmaps_optimal_placement/queries.db";
}
