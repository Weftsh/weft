-------------------------- MODULE StripeEndpointMC --------------------------
(* An older and a newer control plane in a deploy, and a person. *)
EXTENDS StripeEndpoint

MCPlanes == {"old", "new"}
MCNeeds == [p \in MCPlanes |-> IF p = "old" THEN {"sub"} ELSE {"sub", "paid"}]
MCExtra == {"theirs"}
=============================================================================
