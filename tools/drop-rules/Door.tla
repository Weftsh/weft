-------------------------------- MODULE Door --------------------------------
(* Not a model of Weft's: a small one whose rules drop_rules_test.py takes away. Commits are pushed, one deploy goes  *)
(* at a time, and what it puts live is never older than what is. `Start` and `keeps` stand for the two mistakes that  *)
(* made the tool: a rule of MainDeploys.tla and one of AppMemory.tla could go, and every claim still held.            *)
EXTENDS Naturals, Sequences

VARIABLES pushed, size, going, live, cut
vars == <<pushed, size, going, live, cut>>

Sizes == <<3, 1>>

TypeOK ==
    /\ pushed \in 0..Len(Sizes) /\ going \in 0..Len(Sizes) /\ live \in 0..Len(Sizes)
    /\ size \in 0..3 /\ cut \in BOOLEAN

Init == pushed = 0 /\ size = 0 /\ going = 0 /\ live = 0 /\ cut = FALSE

\* Without its guard TLC stops with an error: there is no third size.
Push ==
    /\ pushed < Len(Sizes)
    /\ pushed' = pushed + 1 /\ size' = Sizes[pushed + 1]
    /\ UNCHANGED <<going, live, cut>>

Start ==
    /\ going = 0
    /\ going' = pushed /\ cut' = (cut \/ going # 0)
    /\ UNCHANGED <<pushed, size, live>>

End ==
    /\ LET keeps == going < live
           next == IF keeps THEN live ELSE going
       IN live' = next
    /\ going' = 0
    /\ UNCHANGED <<pushed, size, cut>>

Next == Push \/ Start \/ End

Spec == Init /\ [][Next]_vars /\ WF_vars(Push) /\ WF_vars(End) /\ SF_vars(going = 0 /\ Start)

NeverCut == ~cut
NeverBack == [][live' >= live]_vars
NewestIsLive == <>[](live = Len(Sizes))
=============================================================================
