-------------------------- MODULE MovesServiceMC ---------------------------
(* A marketplace service that wants the room a move, a placement and a     *)
(* failover want, provisioned and deleted at any point, with A or B dying  *)
(* at any point too. No request arrives: what a service holds changes      *)
(* nothing for one, and MovesMC and MovesFailMC have them.                 *)
EXTENDS Moves

MCRequests == {}
=============================================================================
