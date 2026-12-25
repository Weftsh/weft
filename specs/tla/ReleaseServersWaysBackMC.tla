---------------------- MODULE ReleaseServersWaysBackMC ----------------------
(* Two ways back and one that goes forward at once, and two calls are gone midway. *)
EXTENDS ReleaseServers

MCForwards == {"f1"}
MCBacks == {"b1", "b2"}
MCSections == {}
=============================================================================
