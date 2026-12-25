-------------------------- MODULE ReleaseServersMC --------------------------
(* Two that go forward, a way back and a section at once, and one call is gone midway. *)
EXTENDS ReleaseServers

MCForwards == {"f1", "f2"}
MCBacks == {"b1"}
MCSections == {"s"}
=============================================================================
