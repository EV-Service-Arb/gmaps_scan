#:schema gmaps_optimal_placement.module.nix
{
  age = {
    communes = "1y";
    inventory = "1w";
    ordering = "1y";
  };
  depth = 3; # pages of 20 a run's searches go down, until the GUI says otherwise
  maps_key = { env = "GOOGLE_MAPS_KEY"; };
  places_key = { env = "GOOGLE_MAPS_KEY_EVINVEST"; }; # buys a study run in the GUI
  precision = 0; # a run's lattice step × 2^-precision
  queries_cache = "/home/v/.local/share/gmaps_optimal_placement/queries.db";
}
