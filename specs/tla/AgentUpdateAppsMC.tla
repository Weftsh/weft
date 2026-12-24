------------------------- MODULE AgentUpdateAppsMC -------------------------
(* What servers say of their apps: `AgentUpdateTeamsMC`'s servers, on each  *)
(* of which the release runs, and on some of which, or all, it breaks the   *)
(* apps. One of them may take it after the rollout has finished.            *)
EXTENDS AgentUpdateTeamsMC

\* One team's (its canary, its late one, both of the other's), some of each, and all.
MCMayBreak == {{"a1"}, {"a4"}, {"a2", "a3"}, {"a2", "a4"}, MCAgents}
=============================================================================
