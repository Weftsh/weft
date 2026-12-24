--------------------------- MODULE AgentUpdateMC ---------------------------
(* Three agents of two teams, one first reached by each stage; the last may *)
(* vanish. Two control planes hear them, each working from what it last     *)
(* read. The release runs on every server, or on none, or runs on every one *)
(* and breaks its apps.                                                     *)
EXTENDS AgentUpdateClaims

MCAgents == {"a1", "a2", "a3"}
MCPlanes == {"p1", "p2"}
MCCohort == [a \in MCAgents |-> CASE a = "a1" -> 1 [] a = "a2" -> 2 [] OTHER -> 3]
MCTeam == [a \in MCAgents |-> IF a = "a1" THEN "t1" ELSE "t2"]
MCMayVanish == {"a3"}
MCMayFail == {{}, MCAgents}
MCMayBreak == {{}, MCAgents}
MCNone == {}
=============================================================================
