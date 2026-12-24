------------------------- MODULE WarmDependenciesMC -------------------------
(* What must never happen: four pushes with up to three names between      *)
(* them, and two archives kept where the release keeps three. Enough for   *)
(* one to be removed as old while main goes back to its name.              *)
EXTENDS WarmDependencies
=============================================================================
