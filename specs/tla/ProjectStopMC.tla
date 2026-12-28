---------------------------- MODULE ProjectStopMC ----------------------------
(* One app that two servers may run, stopped twice, and one deploy: what    *)
(* must never happen.                                                       *)
EXTENDS ProjectStop

MCServers == {"a", "b"}
MCDeploys == {"d1"}
=============================================================================
