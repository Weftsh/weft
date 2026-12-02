---------------------------- MODULE ServerLifecycleMC ----------------------------
(* Two servers that may be made, two control planes, a limit of one, one crash. *)
EXTENDS ServerLifecycle

MCIds == {"s1", "s2"}
MCPlanes == {"p1", "p2"}
=============================================================================
