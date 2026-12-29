----------------------- MODULE WarmDependenciesOrderMC -----------------------
(* What must never happen, with the runs in every order: three pushes, and *)
(* two archives kept. Enough for the runs of two older pushes to come      *)
(* after the newest one's, and to push its archive out.                    *)
EXTENDS WarmDependencies
=============================================================================
