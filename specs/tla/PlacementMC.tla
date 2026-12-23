---------------------------- MODULE PlacementMC ----------------------------
(* Four servers, two apps, two builds each: s1, s2 and a1 are one team's,  *)
(* s3, s4 and a2 another's, so each app can be raced for by two servers.   *)
(* Every job ends, so every build is claimed in the end.                   *)
EXTENDS Placement

MCServers == {"s1", "s2", "s3", "s4"}
MCApps == {"a1", "a2"}
MCTeamOf == [x \in MCServers \cup MCApps |-> IF x \in {"s1", "s2", "a1"} THEN "t1" ELSE "t2"]
=============================================================================
