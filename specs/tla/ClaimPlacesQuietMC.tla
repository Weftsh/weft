------------------------- MODULE ClaimPlacesQuietMC -------------------------
(* A server of a team that changes without end beside two of a team where nothing does; one place. *)
EXTENDS ClaimPlaces

MCClaims == {"news", "quiet", "still"}
MCQuiet == {"quiet", "still"}
MCServer == [c \in MCClaims |-> c]
=============================================================================
