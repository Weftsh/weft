---------------------------- MODULE LogBatchesMC ----------------------------
(* Two streams with as many lines as are kept. Two servers send lines of both at once, one naming them the other way *)
(* round and one with two of a stream, and once both are kept a third batch names both.                              *)
EXTENDS LogBatches

MCBatches == {"first", "second", "third"}
MCSends == [b \in MCBatches |-> CASE b = "first" -> <<1, 2, 1>> [] b = "second" -> <<2, 1>> [] OTHER -> <<1, 2>>]
MCBefore == {<<1, 1>>, <<2, 2>>, <<1, 3>>, <<2, 4>>}
MCFalling == {"second"}
=============================================================================
