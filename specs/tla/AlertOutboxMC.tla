--------------------------- MODULE AlertOutboxMC ---------------------------
(* Two control planes, two addresses, three claims, a lease of two ticks. *)
EXTENDS AlertOutbox

MCControlPlanes == {"c1", "c2"}
MCAddresses == {"a1", "a2"}
=============================================================================
