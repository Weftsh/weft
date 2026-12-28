------------------------- MODULE ServerLifecycleTeamsMC -------------------------
(* Two teams, each with an account of its own and a server it may make there,   *)
(* and two control planes whose passes may be for either team, with one crash.  *)
(* ServerLifecycleMC checks what happens inside one team's account; this checks *)
(* that one team's passes never settle or destroy another's servers. No account *)
(* takes the place of another here: two teams' share nothing, and what that     *)
(* does to one team's is checked there.                                         *)
EXTENDS ServerLifecycleClaims

MCIds == {"a1", "b1"}
MCPlanes == {"p1", "p2"}
MCTeamOf == [s \in MCIds |-> IF s = "a1" THEN "t1" ELSE "t2"]
MCAccountOf == [s \in MCIds |-> IF s = "a1" THEN 1 ELSE 2]
MCAccountsOf == [t \in {"t1", "t2"} |-> IF t = "t1" THEN {1} ELSE {2}]
MCReplaceable == {}
=============================================================================
