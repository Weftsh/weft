------------------------- MODULE PlacementAtWorkMC -------------------------
(* One team with two servers and three apps, two builds each. s1 ends each *)
(* of its jobs; s2 may be at one for ever. PlacementMC checks two teams    *)
(* whose servers all come back; this checks that no new app waits for a    *)
(* server that does not. Each server has room for all three apps.          *)
EXTENDS Placement

MCServers == {"s1", "s2"}
MCApps == {"a1", "a2", "a3"}
MCServices == {}
MCTeamOf == [x \in MCServers \cup MCApps |-> "t1"]
MCEnds == {"s1"}
=============================================================================
