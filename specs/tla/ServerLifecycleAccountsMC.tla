------------------------ MODULE ServerLifecycleAccountsMC ------------------------
(* One team with two accounts, in every mode it may set each to, and a server it   *)
(* may make in the second; one control plane, which may crash once.                *)
EXTENDS ServerLifecycleClaims

MCIds == {"s1"}
MCPlanes == {"p1"}
MCTeamOf == [s \in MCIds |-> "t1"]
MCAccountOf == [s \in MCIds |-> 2]
MCAccountsOf == [t \in {"t1"} |-> {1, 2}]
=============================================================================
