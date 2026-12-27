----------------------------- MODULE ClaimPlacesMC -----------------------------
(* The agents of two servers, one place, and two changes. *)
EXTENDS ClaimPlaces

MCClaims == {"one", "other"}
MCServer == [c \in MCClaims |-> c]
=============================================================================
