------------------------- MODULE KeptAnswersGoneMC -------------------------
(* What must happen in the end, apart from KeptAnswersMC because it takes  *)
(* TLC longest. Nobody is moved: that only ever drops an answer. So all    *)
(* are on one team, who signs in changes nothing, and one person will do.  *)
EXTENDS KeptAnswersMC

OnePerson == {"ada"}
=============================================================================
