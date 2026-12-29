---------------------------- MODULE PlacementMC ----------------------------
(* Four servers, two apps, two builds each: s1, s2 and a1 are one team's,  *)
(* s3, s4 and a2 another's, so each app can be raced for by two servers.   *)
(* Every job ends, so every build is claimed in the end. A server has room *)
(* for one, and v1 is a service of the first team's: an app and a service  *)
(* that both want the last room, and room for the app on the other server. *)
EXTENDS Placement

MCServers == {"s1", "s2", "s3", "s4"}
MCApps == {"a1", "a2"}
MCServices == {"v1"}
MCTeamOf == [x \in MCServers \cup MCApps \cup MCServices |->
    IF x \in {"s1", "s2", "a1", "v1"} THEN "t1" ELSE "t2"]
=============================================================================
