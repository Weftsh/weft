------------------------------ MODULE TestPorts ------------------------------
(***************************************************************************)
(* Test ports: how copies of one test that run at the same time on one     *)
(* machine never take each other's ports, and how none finds a port of its *)
(* own still bound (tools/lib/e2e-up_test.py).                             *)
(*                                                                         *)
(* The numbers are in blocks. A copy goes through the blocks once, from    *)
(* where it begins. It binds the first number of a block, its mark, and    *)
(* keeps it until it ends; a block whose mark is bound it passes over. The *)
(* others are ports: it picks one by binding it and letting it go, as what *)
(* it is for binds it later, a step apart, and lets go of it again. Once   *)
(* it has all its ports its tests run, side by side, and start programs. A *)
(* program has every socket of the copy until it runs, so a port that is   *)
(* being looked at then stays bound a moment longer than the copy keeps it.*)
(* A copy may end at any moment, which lets go of all it holds.            *)
(*                                                                         *)
(* Mode "marked" is that. "unmarked": no marks (the test until #1091).     *)
(* "early": it lets go of the mark once it has looked at a port.           *)
(* "anywhere": a block may begin at any number, so that the blocks of two  *)
(* copies may overlap. "together": it picks ports while its tests start    *)
(* programs.                                                               *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Copies,
    Blocks,     \* how many blocks there are
    Size,       \* how many numbers a block has, its mark among them
    Wanted,     \* how many ports a copy picks
    Free,
    Mode

VARIABLES
    first,      \* first[c]: the number copy c begins at
    tried,      \* tried[c]: how many numbers it is past
    step,       \* step[c]: "next", "let go", "picked", "out" (no number is left) or "ended"
    held,       \* held[n]: the copy that has number n bound now, or Free
    kept,       \* the numbers a program that was started, and does not run yet, has bound
    given,      \* given[c]: the ports copy c has picked, to use whenever it likes
    refused     \* a copy found a port it had picked bound

vars == <<first, tried, step, held, kept, given, refused>>

Last == Blocks * Size
Numbers == 1..Last
Starts == {n \in Numbers : Mode = "anywhere" \/ n % Size = 1}

At(c) == ((first[c] - 1 + tried[c]) % Last) + 1
AtMark(c) == tried[c] % Size = 0
MarkOf(c) == ((first[c] - 1 + (tried[c] \div Size) * Size) % Last) + 1
Bound(n) == held[n] /= Free \/ n \in kept

TypeOK ==
    /\ first \in [Copies -> Starts]
    /\ tried \in [Copies -> 0..Last]
    /\ step \in [Copies -> {"next", "let go", "picked", "out", "ended"}]
    /\ held \in [Numbers -> Copies \cup {Free}]
    /\ kept \subseteq Numbers
    /\ given \in [Copies -> SUBSET Numbers]
    /\ refused \in BOOLEAN

Init ==
    /\ first \in [Copies -> Starts]
    /\ tried = [c \in Copies |-> 0]
    /\ step = [c \in Copies |-> "next"]
    /\ held = [n \in Numbers |-> Free]
    /\ kept = {}
    /\ given = [c \in Copies |-> {}]
    /\ refused = FALSE

\* It binds the mark of the next block and keeps it, or passes the whole block over.
TakeMark(c) ==
    /\ step[c] = "next"
    /\ tried[c] < Last
    /\ AtMark(c)
    /\ IF Mode /= "unmarked" /\ Bound(At(c))
       THEN tried' = [tried EXCEPT ![c] = @ + Size] /\ UNCHANGED held
       ELSE /\ tried' = [tried EXCEPT ![c] = @ + 1]
            /\ held' = IF Mode = "unmarked" THEN held ELSE [held EXCEPT ![At(c)] = c]
    /\ UNCHANGED <<first, step, kept, given, refused>>

\* It binds the next port, or finds it bound and goes on to the one after.
Look(c) ==
    /\ step[c] = "next"
    /\ tried[c] < Last
    /\ ~AtMark(c)
    /\ IF Bound(At(c))
       THEN tried' = [tried EXCEPT ![c] = @ + 1] /\ UNCHANGED <<step, held>>
       ELSE /\ held' = [held EXCEPT ![At(c)] = c]
            /\ step' = [step EXCEPT ![c] = "let go"]
            /\ UNCHANGED tried
    /\ UNCHANGED <<first, kept, given, refused>>

\* It lets go of the port, for what is to bind it: the port is picked.
LetGo(c) ==
    /\ step[c] = "let go"
    /\ held' = [n \in Numbers |->
           IF n = At(c) \/ (Mode = "early" /\ n = MarkOf(c)) THEN Free ELSE held[n]]
    /\ given' = [given EXCEPT ![c] = @ \cup {At(c)}]
    /\ tried' = [tried EXCEPT ![c] = @ + 1]
    /\ step' = [step EXCEPT ![c] = IF Cardinality(given[c]) + 1 = Wanted THEN "picked" ELSE "next"]
    /\ UNCHANGED <<first, kept, refused>>

RunOut(c) ==
    /\ step[c] = "next"
    /\ tried[c] = Last
    /\ step' = [step EXCEPT ![c] = "out"]
    /\ UNCHANGED <<first, tried, held, kept, given, refused>>

\* Its tests run: once all ports are picked, or beside the picking.
Runs(c) == step[c] = "picked" \/ (Mode = "together" /\ step[c] \in {"next", "let go"})

\* A test starts a program, which has the port that is being looked at too, if there is one.
Start(c) ==
    /\ Runs(c)
    /\ kept' = kept \cup (IF step[c] = "let go" THEN {At(c)} ELSE {})
    /\ UNCHANGED <<first, tried, step, held, given, refused>>

\* That program runs, and has none of the copy's sockets any more.
Started(n) ==
    /\ n \in kept
    /\ kept' = kept \ {n}
    /\ UNCHANGED <<first, tried, step, held, given, refused>>

\* What a test is about binds a port the test was given.
Use(c, n) ==
    /\ Runs(c)
    /\ n \in given[c]
    /\ held[n] /= c
    /\ IF Bound(n)
       THEN refused' = TRUE /\ UNCHANGED held
       ELSE held' = [held EXCEPT ![n] = c] /\ UNCHANGED refused
    /\ UNCHANGED <<first, tried, step, kept, given>>

StopUsing(c, n) ==
    /\ n \in given[c]
    /\ held[n] = c
    /\ held' = [held EXCEPT ![n] = Free]
    /\ UNCHANGED <<first, tried, step, kept, given, refused>>

\* It is done, or killed.
End(c) ==
    /\ step[c] /= "ended"
    /\ step' = [step EXCEPT ![c] = "ended"]
    /\ held' = [n \in Numbers |-> IF held[n] = c THEN Free ELSE held[n]]
    /\ given' = [given EXCEPT ![c] = {}]
    /\ UNCHANGED <<first, tried, kept, refused>>

Pick(c) == TakeMark(c) \/ Look(c) \/ LetGo(c) \/ RunOut(c)

Next ==
    \/ \E c \in Copies : Pick(c) \/ Start(c) \/ End(c) \/ \E n \in Numbers : Use(c, n) \/ StopUsing(c, n)
    \/ \E n \in Numbers : Started(n)

Spec == Init /\ [][Next]_vars /\ \A c \in Copies : WF_vars(Pick(c))

\* No port is two copies' at the same time.
NeverShared == \A c, d \in Copies : c /= d => given[c] \cap given[d] = {}

\* What a test is about finds each port it was given free.
NeverRefused == ~refused

\* With blocks enough for all, nobody runs out of them.
NobodyRunsOut == \A c \in Copies : step[c] /= "out"

\* Each copy has all its ports in the end, unless it ended first.
PicksAll == \A c \in Copies : <>(step[c] \in {"picked", "ended"})

=============================================================================
