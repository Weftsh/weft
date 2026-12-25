------------------------- MODULE SpreadMemoryMovesMC -------------------------
(* The home moves for a drain and its server fails, either one first, in a    *)
(* production that starts with any figure. One deploy after the first.        *)
EXTENDS SpreadMemory

MCCap == [s \in Servers |-> 3]
=============================================================================
