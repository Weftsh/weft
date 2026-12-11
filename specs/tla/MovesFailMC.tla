---------------------------- MODULE MovesFailMC ----------------------------
(* A or B dying at any point of two moves (decision 0177), and the failover starting what it ran elsewhere; one
   request, arriving at any point, wherever a resolver may send it. *)
EXTENDS Moves

MCRequests == {"r1"}
=============================================================================
