--------------------------- MODULE EdgeAddressMC ---------------------------
(* Two control planes and three servers, two of them holding the address, *)
(* with up to two failures, recoveries or drains between them.          *)
EXTENDS EdgeAddress

MCPlanes == {"p1", "p2"}
MCServers == {"s1", "s2", "s3"}
MCNear == MCServers
=============================================================================
