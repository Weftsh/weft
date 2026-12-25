-------------------------- MODULE ReleaseFinishMC --------------------------
(* Three calls at once for two issues, one of them gone midway.             *)
EXTENDS ReleaseFinish

MCCallers == {"a", "b", "c"}
MCIssues == {1, 2}
=============================================================================
