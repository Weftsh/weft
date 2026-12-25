--------------------------- MODULE EdgeAddressMC ---------------------------
(* Two control planes and three servers, any two of them the holder and   *)
(* the standby to begin with, and up to two changes: an agent cut off or  *)
(* back, a router stopped or back, a drain, an answer lost.               *)
EXTENDS EdgeAddress

MCPlanes == {"p1", "p2"}
MCServers == {"s1", "s2", "s3"}
MCNear == MCServers
MCStarts == {<<h, b, at>> \in MCServers \X MCServers \X MCServers : h # b /\ at = h}
=============================================================================
