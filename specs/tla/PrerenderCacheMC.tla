--------------------------- MODULE PrerenderCacheMC ---------------------------
(* A page and its page data in one group; the data changing twice, the app   *)
(* asking for two revalidations, and the clock running to three with entries  *)
(* fresh for one tick.                                                       *)
EXTENDS PrerenderCache

MCKeys == {"page", "data"}
=============================================================================
