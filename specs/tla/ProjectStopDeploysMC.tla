------------------------ MODULE ProjectStopDeploysMC ------------------------
(* Two deploys on one server, asked for before a stop or since: what must    *)
(* happen in the end.                                                       *)
EXTENDS ProjectStopClaims

MCServers == {"a"}
MCDeploys == {"d1", "d2"}
MCOne == {"d1"}
=============================================================================
