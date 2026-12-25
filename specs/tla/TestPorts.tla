------------------------------ MODULE TestPorts ------------------------------
(***************************************************************************)
(* Test ports: how copies of one test that run at the same time on one     *)
(* machine never take each other's ports (tools/lib/e2e-up_test.py).       *)
(*                                                                         *)
(* A copy goes through the numbers once, from where it begins. It picks a  *)
(* port by binding it and letting it go, as the program it is for binds    *)
(* it later, a step apart, and lets go of it again. A copy may end at any  *)
(* moment, which lets go of all it holds.                                  *)
(*                                                                         *)
(* Mode "marked": ports are the odd numbers, and a copy first binds the    *)
(* even one after a port, its mark, and keeps it until it ends. "unmarked":*)
(* it binds the port alone (the test until #1091). "early": it lets go of  *)
(* the mark once it has looked at the port. "every": any number may be a   *)
(* port, so that one copy's mark may be the port of another.               *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Copies,
    Last,       \* the numbers are 1..Last, and Last is even
    Wanted,     \* how many ports a copy picks
    Free,
    Mode

VARIABLES
    first,      \* first[c]: the number copy c begins at
    tried,      \* tried[c]: how many numbers it is past
    step,       \* step[c]: "mark", "look", "let go", "picked", "out" (no number is left) or "ended"
    held,       \* held[n]: the copy that has number n bound now, or Free
    given,      \* given[c]: the ports copy c has picked, to use whenever it likes
    refused     \* a copy found a port it had picked bound by another

vars == <<first, tried, step, held, given, refused>>

Numbers == 1..Last
Stride == IF Mode \in {"marked", "early"} THEN 2 ELSE 1
Tries == Last \div Stride
Starts == {n \in Numbers : Stride = 1 \/ n % 2 = 1}
Marks == Mode /= "unmarked"

Port(c) == ((first[c] - 1 + tried[c] * Stride) % Last) + 1
Mark(c) == (Port(c) % Last) + 1

TypeOK ==
    /\ first \in [Copies -> Starts]
    /\ tried \in [Copies -> 0..Tries]
    /\ step \in [Copies -> {"mark", "look", "let go", "picked", "out", "ended"}]
    /\ held \in [Numbers -> Copies \cup {Free}]
    /\ given \in [Copies -> SUBSET Numbers]
    /\ refused \in BOOLEAN

Init ==
    /\ first \in [Copies -> Starts]
    /\ tried = [c \in Copies |-> 0]
    /\ step = [c \in Copies |-> "mark"]
    /\ held = [n \in Numbers |-> Free]
    /\ given = [c \in Copies |-> {}]
    /\ refused = FALSE

\* On to the next number.
PassOver(c) ==
    /\ tried' = [tried EXCEPT ![c] = @ + 1]
    /\ step' = [step EXCEPT ![c] = "mark"]
    /\ UNCHANGED <<first, given, refused>>

\* It binds the mark of the next port, and keeps it.
TakeMark(c) ==
    /\ step[c] = "mark"
    /\ tried[c] < Tries
    /\ IF Marks /\ held[Mark(c)] /= Free
       THEN PassOver(c) /\ UNCHANGED held
       ELSE /\ held' = IF Marks THEN [held EXCEPT ![Mark(c)] = c] ELSE held
            /\ step' = [step EXCEPT ![c] = "look"]
            /\ UNCHANGED <<first, tried, given, refused>>

\* It binds the port itself, or finds it held and lets go of the mark.
Look(c) ==
    /\ step[c] = "look"
    /\ IF held[Port(c)] /= Free
       THEN /\ held' = IF Marks THEN [held EXCEPT ![Mark(c)] = Free] ELSE held
            /\ PassOver(c)
       ELSE /\ held' = [held EXCEPT ![Port(c)] = c]
            /\ step' = [step EXCEPT ![c] = "let go"]
            /\ UNCHANGED <<first, tried, given, refused>>

\* It lets go of the port, for the program that is to bind it: the port is picked.
LetGo(c) ==
    /\ step[c] = "let go"
    /\ held' = [n \in Numbers |->
           IF n = Port(c) \/ (Mode = "early" /\ n = Mark(c)) THEN Free ELSE held[n]]
    /\ given' = [given EXCEPT ![c] = @ \cup {Port(c)}]
    /\ tried' = [tried EXCEPT ![c] = @ + 1]
    /\ step' = [step EXCEPT ![c] = IF Cardinality(given[c]) + 1 = Wanted THEN "picked" ELSE "mark"]
    /\ UNCHANGED <<first, refused>>

RunOut(c) ==
    /\ step[c] = "mark"
    /\ tried[c] = Tries
    /\ step' = [step EXCEPT ![c] = "out"]
    /\ UNCHANGED <<first, tried, held, given, refused>>

\* What the copy tests binds a port it was given, while the copy may still pick others: its tests run side by side.
Use(c, n) ==
    /\ n \in given[c]
    /\ held[n] /= c
    /\ IF held[n] = Free
       THEN held' = [held EXCEPT ![n] = c] /\ UNCHANGED refused
       ELSE refused' = TRUE /\ UNCHANGED held
    /\ UNCHANGED <<first, tried, step, given>>

StopUsing(c, n) ==
    /\ n \in given[c]
    /\ held[n] = c
    /\ held' = [held EXCEPT ![n] = Free]
    /\ UNCHANGED <<first, tried, step, given, refused>>

\* It is done, or killed.
End(c) ==
    /\ step[c] /= "ended"
    /\ step' = [step EXCEPT ![c] = "ended"]
    /\ held' = [n \in Numbers |-> IF held[n] = c THEN Free ELSE held[n]]
    /\ given' = [given EXCEPT ![c] = {}]
    /\ UNCHANGED <<first, tried, refused>>

Pick(c) == TakeMark(c) \/ Look(c) \/ LetGo(c) \/ RunOut(c)

Next == \E c \in Copies : Pick(c) \/ End(c) \/ \E n \in Numbers : Use(c, n) \/ StopUsing(c, n)

Spec == Init /\ [][Next]_vars /\ \A c \in Copies : WF_vars(Pick(c))

\* No port is two copies' at the same time.
NeverShared == \A c, d \in Copies : c /= d => given[c] \cap given[d] = {}

\* What a copy tests finds each port it was given free.
NeverRefused == ~refused

\* With numbers enough for all, nobody runs out of them.
NobodyRunsOut == \A c \in Copies : step[c] /= "out"

\* Each copy has all its ports in the end, unless it ended first.
PicksAll == \A c \in Copies : <>(step[c] \in {"picked", "ended"})

=============================================================================
