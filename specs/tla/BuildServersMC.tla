---------------------------- MODULE BuildServersMC ----------------------------
(* Two build servers, jobs of two attempts, and up to three times a build server goes offline or comes back. *)
EXTENDS BuildServers

MCBuildServers == {"b1", "b2"}
=============================================================================
