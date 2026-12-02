---------------------------- MODULE AliasSwapMC ----------------------------
(* Three revisions, two actors racing, one revision kept for rollback.     *)
EXTENDS AliasSwap

MCRevisions == {"r1", "r2", "r3"}
MCActors == {"a1", "a2"}
=============================================================================
