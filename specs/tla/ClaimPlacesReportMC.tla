-------------------------- MODULE ClaimPlacesReportMC --------------------------
(* A server that claims beside two that send one report after another; one place, one of the
   loops', and no change: `ClaimPlacesMC` has those. *)
EXTENDS ClaimPlaces

MCClaims == {"claim", "one", "other"}
MCReports == {"one", "other"}
MCServer == [c \in MCClaims |-> c]
=============================================================================
