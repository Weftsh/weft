------------------------- MODULE ServiceOpsTidyMC -------------------------
(* One service, two backups or restores, and an agent that gets to stop and remove what it is to. Apart from           *)
(* `ServiceOpsMC`, whose every claim of what happens in the end would cost more with these.                           *)
EXTENDS ServiceOpsClaims

\* What the agent is asked for no more, it ends.
Drops == \E w \in Works : w # work /\ End(w, FALSE)

TidySpec == Spec /\ WF_vars(Drops) /\ WF_vars(Stop) /\ WF_vars(Tidy)

\* What a restore that did not end well left is gone at some point, whatever became of its agent.
HalfGoes == half ~> ~half
=============================================================================
