-------------------------- MODULE BuildServersSlipsMC --------------------------
(* Two deploys of one app whose server carries build or not, and two build servers, where a deployment and its job *)
(* disagree once (Slips): jobs of one attempt, and servers that are online or away, at work or free, from the      *)
(* start, and only come back.                                                                                      *)
EXTENDS BuildServers

MCBuildServers == {"b1", "b2"}
=============================================================================
