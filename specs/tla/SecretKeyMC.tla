----------------------------- MODULE SecretKeyMC -----------------------------
(* Two control planes, two values, one server, and three writes.             *)
EXTENDS SecretKey

MCPlanes == {"p1", "p2"}
MCValues == {"v1", "v2"}
MCServers == {"s1"}
=============================================================================
