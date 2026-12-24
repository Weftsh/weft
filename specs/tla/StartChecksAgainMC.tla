-------------------------- MODULE StartChecksAgainMC --------------------------
(* One runtime killed twice, also while it clears away what its first start *)
(* left, beside one that starts once.                                       *)
EXTENDS StartChecks
MCRuntimes == {"agent", "service"}
MCStarts == [r \in MCRuntimes |-> IF r = "agent" THEN 3 ELSE 1]
=============================================================================
