------------------------- MODULE WarmDependenciesMC -------------------------
(* What must never happen: four pushes with up to three names between      *)
(* them, and two archives kept where the release keeps three. Enough for   *)
(* one to be removed as old while main goes back to its name.              *)
(*                                                                         *)
(* In any order of the runs this has three times the states. So here each  *)
(* begins to wait, and has its turn, after those of older pushes, and      *)
(* WarmDependenciesOrderMC has the same claims in every order. The broken  *)
(* versions of this one come in every order: none names `InOrder`.         *)
EXTENDS WarmDependencies

InOrder == \A r \in Runs, state \in {"comes", "waits"} :
    run[r] = state /\ run'[r] \notin {state, "cut"} => \A q \in 1..(r - 1) : run[q] # state
=============================================================================
