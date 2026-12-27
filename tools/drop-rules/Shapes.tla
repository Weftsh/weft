------------------------------- MODULE Shapes -------------------------------
(* Not a model of Weft's: every way a rule is written, for drop_rules_test.py, which says which lines it must find. *)
EXTENDS Naturals

VARIABLES a, b
vars == <<a, b>>

Init == a = 0 /\ b = 0 /\ IF a = 0 THEN TRUE ELSE FALSE

Low(n) == n < 2 /\ n >= 0

Set(n) == b' = IF n > 1 THEN 1 ELSE n

TwoOnALine == a = 0 /\ b # 1 /\ a' = 1 /\ UNCHANGED b

ShortBeforeAList ==
    /\ LET p == a = 1 IN
       IF p THEN /\ a' = 0
                 /\ Set(a)
            ELSE /\ b = 0 /\ Low(a)
                 /\ UNCHANGED vars

OverLines ==
    /\ \/ a = 1  \* a note
       \/ b = 1
    /\ (a < 2 /\ b < 2)
    /\ a' = 0 /\ b' = 0

Within ==
    \/ \E n \in {0, 1} :
        /\ \A m \in {0, 1} : m = n => a # m
        /\ LET Go == b = n /\ b' = 0 IN Go /\ a' = n
    \/ CASE a = 1 -> b = 1 /\ UNCHANGED vars
         [] OTHER -> UNCHANGED vars

NotReached == a = 1 /\ a' = 0 /\ b' = 0

Next == TwoOnALine \/ ShortBeforeAList \/ OverLines \/ Within \/ (a = b /\ UNCHANGED vars)

Spec == Init /\ [][Next]_vars /\ WF_vars(b = 1 /\ OverLines)

Claim == [][a = 0 /\ b = 0 => a' < 2]_vars
=============================================================================
