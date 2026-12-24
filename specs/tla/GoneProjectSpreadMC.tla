------------------------ MODULE GoneProjectSpreadMC ------------------------
(* A claim, a booking and a spread, each made twice, beside a deletion     *)
(* that may stop part way once and be asked for again.                     *)
EXTENDS GoneProject

MCClaims == {"claim"}
MCBookings == {"booking"}
MCSpreadings == {"spreading"}
MCSwitches == {}
=============================================================================
