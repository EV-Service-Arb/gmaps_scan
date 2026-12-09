Google's list of places for a term about an area, and a place described, answered by whichever provider a
run names ([`gmaps_scan_core::Via`]). [`Listings`] answers a core `Ask::Listing` as a [`gmaps_scan_core::Listed`]
and an `Ask::Place` as a [`gmaps_scan_core::Place`], whoever answered, and says what it cost in USD
([`Bought`]); what a listing can come to is priced before it is asked ([`listing_most`]). A host names a provider only where it builds the [`Config`].

- **Google Places**: Text Search, a listing's pages chained inside one ask, and Place Details, on the key the
  host hands each ask.
- **DataForSEO**: its live Maps SERP — a tile's at the zoom whose measured viewport holds it, the places
  outside the tile dropped — and its live Business Profile for a place, on the host's account.

A refusal is [`Refused::Ask`] (this ask alone, asked again on a resume), [`Refused::Run`] (nothing more until a
person fixes it) or [`Refused::Key`] (the Places key is [`Spent`] for a window: a host with others asks on the
next). Never an answer.
