#:schema gmaps_optimal_placement.module.nix
{
  age = {
    communes = "1y";
    inventory = "1w";
    ordering = "1y";
  };
  depth = 3;
  maps_key = { env = "GOOGLE_MAPS_BROWSER_KEY_EVINVEST"; }; # evinvest: the account billing is open on, as is places_key
  places_key = { env = "GOOGLE_MAPS_KEY_EVINVEST"; }; # buys a study run in the GUI
  queries_cache = "/home/v/.local/share/gmaps_optimal_placement/queries.db";
}
