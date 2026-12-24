----------------------- MODULE WarmDependenciesEndsMC -----------------------
(* What must happen in the end, which takes TLC five times as long for the *)
(* same states: three pushes, and one archive kept. Still enough for one   *)
(* to be removed as old while main goes back to its name.                  *)
EXTENDS WarmDependencies
=============================================================================
