--------------------------- MODULE AgentUpdateMC ---------------------------
(* Four agents: one in the canary stage, two more in the early stage, one   *)
(* reached only when the release goes to every server.                      *)
EXTENDS AgentUpdate

MCAgents == {"a1", "a2", "a3", "a4"}
MCCohort == [a \in MCAgents |-> CASE a = "a1" -> 1 [] a \in {"a2", "a3"} -> 2 [] OTHER -> 3]
=============================================================================
