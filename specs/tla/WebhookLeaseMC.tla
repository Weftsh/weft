--------------------------- MODULE WebhookLeaseMC ---------------------------
(* Two control planes, a lease of four ticks, a POST of up to two, and three troubles. *)
EXTENDS WebhookLease

MCControlPlanes == {"c1", "c2"}
=============================================================================
