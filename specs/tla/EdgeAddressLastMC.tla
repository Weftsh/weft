------------------------- MODULE EdgeAddressLastMC -------------------------
(* One control plane and two servers, both of which may fail or be drained *)
(* and destroyed, leaving none to take the address.                        *)
EXTENDS EdgeAddress

MCPlanes == {"p1"}
MCServers == {"s1", "s2"}
MCNear == MCServers
MCStarts == {<<"s1", "s2", "s1">>, <<"s2", "s1", "s2">>}
=============================================================================
