--------------------------- MODULE ClaimPlacesCopyMC ---------------------------
(* An agent and a copy of it, which claims with the same server's key; one place, and two changes. *)
EXTENDS ClaimPlaces

MCClaims == {"agent", "copy"}
MCServer == [c \in MCClaims |-> "srv"]
=============================================================================
