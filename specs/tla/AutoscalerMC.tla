--------------------------- MODULE AutoscalerMC ---------------------------
(* Three server ids against a limit of two, so an overshoot is possible;    *)
(* two apps and two control-plane instances, so decisions can interleave.   *)
(* The apps are productions: a server takes them or it does not. Two kinds  *)
(* of app are AutoscalerKindsMC's. No app rests here, which allows more     *)
(* moves than the 24 hours do. What evening out comes to in the end is      *)
(* AutoscalerEvenMC's, and its broken versions here have two servers too.   *)
(* No app comes from a folder but in `must-fail-only`: what holds of those  *)
(* is AutoscalerKindsMC's and AutoscalerEvenMC's.                           *)
EXTENDS AutoscalerClaims

MCServers == {"s1", "s2", "s3"}
MCApps == {"a1", "a2"}
MCScalers == {1, 2}
MCKinds == {"prod"}
MCKindOf == [a \in MCApps |-> "prod"]
MCRoom == [s \in MCServers |-> 3]
MCOrder == [a \in MCApps |-> IF a = "a1" THEN 1 ELSE 2]
MCFoldered == {"a1"}
MCStuck == {"a1"}
MCSettled == {"s1", "s2"}
MCRests == {"moved", "cancelled"}
MCMoved == {"moved"}
=============================================================================
