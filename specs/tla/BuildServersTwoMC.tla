--------------------------- MODULE BuildServersTwoMC ---------------------------
(* Two deploys of one app whose server carries build, and two build servers: jobs of two attempts, and one time a *)
(* build server goes offline or comes back and one time a server goes to work on another job.                     *)
EXTENDS BuildServers

MCBuildServers == {"b1", "b2"}
=============================================================================
