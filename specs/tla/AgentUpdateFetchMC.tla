------------------------- MODULE AgentUpdateFetchMC -------------------------
(* The way to the releases' host cut for the first server a rollout        *)
(* reaches, for a while or for good, with `AgentUpdateMC`'s servers and    *)
(* one control plane to hear them.                                         *)
EXTENDS AgentUpdateMC, AgentUpdateFetch

MCOnePlane == {"p1"}
MCMayNotFetch == {"a1"}
=============================================================================
