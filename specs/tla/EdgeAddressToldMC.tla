------------------------- MODULE EdgeAddressToldMC -------------------------
(* One control plane and three servers, any of which may take the address, *)
(* with up to three changes: neither the holder nor the standby can hold   *)
(* it, and something becomes of the third.                                 *)
EXTENDS EdgeAddress

MCPlanes == {"p1"}
MCServers == {"s1", "s2", "s3"}
MCNear == MCServers
MCStarts == {<<"s1", "s2">>, <<"s2", "s3">>}
=============================================================================
