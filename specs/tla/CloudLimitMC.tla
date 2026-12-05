---------------------------- MODULE CloudLimitMC ----------------------------
(* Two control planes, three servers, a limit connected at two and set to one, *)
(* two or three at any moment.                                                 *)
EXTENDS CloudLimit

MCPlanes == {"p1", "p2"}
MCIds == {"s1", "s2", "s3"}
MCLimits == {1, 2, 3}
=============================================================================
