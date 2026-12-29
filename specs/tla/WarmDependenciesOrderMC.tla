----------------------- MODULE WarmDependenciesOrderMC -----------------------
(* What must never happen, with the runs in every order: three pushes, two *)
(* archives kept, and up to two copies of the workflow. Enough for the     *)
(* runs of two older pushes to come after the newest one's, and to push    *)
(* its archive out. The other configs give every push the same copy.       *)
EXTENDS WarmDependencies
=============================================================================
