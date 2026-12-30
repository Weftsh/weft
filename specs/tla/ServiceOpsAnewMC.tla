------------------------- MODULE ServiceOpsAnewMC -------------------------
(* One service whose template has a restore start it anew from its backup, two backups or restores, and an agent that   *)
(* gets to settle what one before it left. Apart from `ServiceOpsMC`, whose service has one folder.                    *)
EXTENDS ServiceOpsClaims

AnewSpec == Spec /\ WF_vars(Settles) /\ WF_vars(StartsAgain)

\* Whatever became of a restore and its agent, there is one folder again at some point, and the service runs on it.
RunsOnItsData == []<>(Settled /\ upon = {"old"})
=============================================================================
