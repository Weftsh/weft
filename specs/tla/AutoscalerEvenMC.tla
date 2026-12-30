-------------------------- MODULE AutoscalerEvenMC --------------------------
(* Evening out in a pool that has settled (`SettledSpec`), for what happens *)
(* in the end: AutoscalerMC has the whole pool, for what never does. Two    *)
(* servers, one with more room than the other, so an app may go one way and *)
(* not the other; two productions on either or on none, the one that goes   *)
(* first cancelled as often as may be, the other one deployed from a folder *)
(* now and then; and two instances.                                         *)
EXTENDS AutoscalerClaims

MCServers == {"s1", "s2"}
MCApps == {"a1", "a2"}
MCScalers == {1, 2}
MCKinds == {"prod"}
MCKindOf == [a \in MCApps |-> "prod"]
MCRoom == [s \in MCServers |-> IF s = "s1" THEN 3 ELSE 2]
MCOrder == [a \in MCApps |-> IF a = "a1" THEN 1 ELSE 2]
MCFoldered == {"a2"}
MCStuck == {"a1"}
MCRests == {"moved", "cancelled"}
=============================================================================
