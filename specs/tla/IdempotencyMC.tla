---------------------------- MODULE IdempotencyMC ----------------------------
(* Three requests with one key, two bodies. *)
EXTENDS Idempotency

MCRequests == {"r1", "r2", "r3"}
MCBodies == {"b1", "b2"}
=============================================================================
