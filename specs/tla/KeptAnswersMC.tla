--------------------------- MODULE KeptAnswersMC ---------------------------
(* Two tabs, two people, two teams, two sign-ins and two questions: enough  *)
(* for every mistake below, each kept as a must-fail configuration. Which   *)
(* tab is which changes nothing, so TLC looks at one of each such pair.     *)
EXTENDS KeptAnswers, TLC

CONSTANTS left, right

MCTabs == {left, right}
MCPeople == {"ada", "bob"}
MCTeams == {"acme", "bolt"}
TabsAlike == Permutations(MCTabs)
=============================================================================
