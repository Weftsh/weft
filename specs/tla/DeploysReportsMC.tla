---------------------------- MODULE DeploysReportsMC ----------------------------
(* Two production deploys, a person who rolls back or promotes twice, one promotion lost to a control plane that  *)
(* stopped and one report repeated after it was answered. DeploysMC checks three deploys, each heard of once and   *)
(* carried through; this checks what a report repeated does.                                                      *)
EXTENDS Deploys
=============================================================================
