-------------------------- MODULE AppMemoryTargetsMC --------------------------
(* Three servers, so a move cancelled at one may go to another, and a       *)
(* process that uses any amount it may. One deploy after the first.         *)
EXTENDS AppMemoryClaims

MCCap == [s \in Servers |-> IF s = "B" THEN 4 ELSE 3]
=============================================================================
