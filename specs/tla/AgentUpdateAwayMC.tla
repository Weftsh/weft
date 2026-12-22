------------------------- MODULE AgentUpdateAwayMC -------------------------
(* The control planes out of every server's reach for a while, in the      *)
(* middle of a rollout: `AgentUpdateMC`'s servers, with one control plane  *)
(* to hear them, as what two do to each other's writes is checked there.   *)
EXTENDS AgentUpdateMC

MCOnePlane == {"p1"}
=============================================================================
