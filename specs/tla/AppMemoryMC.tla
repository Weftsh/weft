----------------------------- MODULE AppMemoryMC -----------------------------
(* Two servers, two apps and three figures. Two deploys after the first, a  *)
(* drain and a lapsed lease. B never has room for the largest figure, so a  *)
(* deploy may find none anywhere; the naive versions have a B that does.    *)
(* What the process uses is AppMemoryTargetsMC's.                           *)
EXTENDS AppMemoryClaims, TLC

MCCap == [s \in Servers |-> IF s = "B" THEN 2 ELSE 3]
RoomyCap == [s \in Servers |-> IF s = "B" THEN 4 ELSE 3]

\* As in SpreadMemoryMovesMC, of this `Lands`, which has no mark and no older agents.
Rows == place' = place \/ given[by] = 0
          \/ PrintT(<<"ROW", given[by], aside, aside', given'[by'], by' = by>>)
=============================================================================
