------------------------ MODULE AgentUpdateTeamsMC ------------------------
(* What each team's servers may do to the others': four agents of two       *)
(* teams, one of each reached before the last stage and one by it. The      *)
(* release may fail on servers of one or of both, the first may never ask   *)
(* for work, one may vanish and one may call in late. One control plane     *)
(* hears them (`AgentUpdateMC` has two).                                    *)
EXTENDS AgentUpdateClaims

MCAgents == {"a1", "a2", "a3", "a4"}
MCPlanes == {"p1"}
MCCohort == [a \in MCAgents |-> CASE a = "a1" -> 1 [] a = "a2" -> 2 [] OTHER -> 3]
MCTeam == [a \in MCAgents |-> IF a \in {"a1", "a4"} THEN "t1" ELSE "t2"]
MCMayVanish == {"a3"}
\* On none, on one team's (its canary, its late one, both of the other's), on some of each, and on all.
MCMayFail == {{}, {"a1"}, {"a4"}, {"a2", "a3"}, {"a2", "a4"}, MCAgents}
MCMayBeLate == {"a4"}
MCMayIdle == {"a1"}
=============================================================================
