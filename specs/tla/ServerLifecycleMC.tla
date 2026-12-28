---------------------------- MODULE ServerLifecycleMC ----------------------------
(* One team: two servers that may be made, two control planes, a limit of one, one crash. *)
EXTENDS ServerLifecycleClaims

MCIds == {"s1", "s2"}
MCPlanes == {"p1", "p2"}
MCTeamOf == [s \in MCIds |-> "t1"]
MCAccountOf == [s \in MCIds |-> 1]
MCAccountsOf == [t \in {"t1"} |-> {1}]
=============================================================================
