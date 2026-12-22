--------------------------- MODULE AgentReleaseMC ---------------------------
(* Three control planes, in any order and at once: two that name one       *)
(* release, as one that is started again does, and one that names the      *)
(* release before it.                                                      *)
EXTENDS AgentRelease

MCPlanes == {"a1", "a2", "b"}
MCNames == [a1 |-> "1.4.0", a2 |-> "1.4.0", b |-> "1.3.0"]
=============================================================================
