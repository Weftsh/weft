--------------------------- MODULE PlanStandingMC ---------------------------
(* Two control planes, a subscription that changes twice, an event that    *)
(* never arrives, and one control plane stopping part way once.            *)
EXTENDS PlanStanding

MCPlanes == {"p1", "p2"}
=============================================================================
