------------------------ MODULE AutoscalerServicesMC ------------------------
(* Marketplace services on servers, which AutoscalerMC leaves out. Two      *)
(* server ids, either of which may get a service, be drained by a person    *)
(* and be destroyed; one app; and two instances, so that one puts a server  *)
(* back to work between the other's decision to destroy it and the destroy. *)
EXTENDS AutoscalerClaims

MCServers == {"s1", "s2"}
MCApps == {"a1"}
MCScalers == {1, 2}
MCKinds == {"prod"}
MCKindOf == [a \in MCApps |-> "prod"]
MCRoom == [s \in MCServers |-> 3]
MCOrder == [a \in MCApps |-> 1]
MCDrain == {"drain"}
MCDestroy == {"destroy"}
=============================================================================
