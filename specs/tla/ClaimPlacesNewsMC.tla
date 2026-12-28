-------------------------- MODULE ClaimPlacesNewsMC --------------------------
(* Two servers of a team that changes without end beside one of a team where nothing does; one place. *)
EXTENDS ClaimPlaces

MCClaims == {"busy", "busier", "quiet"}
MCQuiet == {"quiet"}
MCServer == [c \in MCClaims |-> c]
=============================================================================
