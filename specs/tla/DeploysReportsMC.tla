---------------------------- MODULE DeploysReportsMC ----------------------------
(* Two production deploys, a person who rolls back or promotes twice, one end lost to a control plane that stopped,  *)
(* at the queue or once the build was kept ready, one server that stops with its report not answered, and one report *)
(* repeated after it was answered. DeploysMC checks three deploys, each heard of once and carried through; this      *)
(* checks who carries one through when nobody was told.                                                              *)
EXTENDS Deploys
=============================================================================
