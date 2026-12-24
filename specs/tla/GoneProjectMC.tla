--------------------------- MODULE GoneProjectMC ---------------------------
(* Two claims, a booking and a switch, each made twice, beside a deletion  *)
(* that may stop part way once and be asked for again.                     *)
EXTENDS GoneProject

MCClaims == {"claim1", "claim2"}
MCBookings == {"booking"}
MCSpreadings == {}
MCSwitches == {"switch"}
=============================================================================
