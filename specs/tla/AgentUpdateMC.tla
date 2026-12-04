--------------------------- MODULE AgentUpdateMC ---------------------------
(* Three agents, one first reached by each stage; the last may vanish. Two  *)
(* control planes hear them, each working from what it last read.          *)
EXTENDS AgentUpdate

MCAgents == {"a1", "a2", "a3"}
MCPlanes == {"p1", "p2"}
MCCohort == [a \in MCAgents |-> CASE a = "a1" -> 1 [] a = "a2" -> 2 [] OTHER -> 3]
MCMayVanish == {"a3"}
=============================================================================
