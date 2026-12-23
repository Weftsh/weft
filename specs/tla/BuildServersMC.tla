---------------------------- MODULE BuildServersMC ----------------------------
(* One deploy of an app whose server carries build or not, and two build servers: jobs of two attempts, up to three *)
(* times a build server goes offline or comes back, and up to two times a server goes to work on another job.      *)
EXTENDS BuildServers

MCBuildServers == {"b1", "b2"}
=============================================================================
