--------------------------- MODULE AutoscalerMC ---------------------------
(* Three server ids against a limit of two, so an overshoot is possible;    *)
(* two apps and two control-plane instances, so decisions can interleave.   *)
EXTENDS Autoscaler

MCServers == {"s1", "s2", "s3"}
MCApps == {"a1", "a2"}
MCScalers == {1, 2}
=============================================================================
