----------------------------- MODULE CheckoutMC -----------------------------
(* Two requests at once, three sessions Stripe may make, and one control    *)
(* plane stopping part way once.                                            *)
EXTENDS Checkout

MCAsks == {"a1", "a2"}
MCSessions == {"s1", "s2", "s3"}
=============================================================================
