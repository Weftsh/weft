--------------------------- MODULE ReleaseServers ---------------------------
(***************************************************************************)
(* The pull requests that move the hosted servers, opened by several calls *)
(* of tools/factory/release.py at once, each from a branch of its own:     *)
(* `servers` to a release, `servers --back` to an earlier one, and         *)
(* `section`, which brings the changelog lines that a `servers` brings     *)
(* too. All of `servers` change one line, so one of them may be merged and *)
(* the others are to be closed. Several calls for the same branch are      *)
(* ReleaseSection.tla. Here a caller is a branch.                          *)
(*                                                                         *)
(* GitHub refuses a second pull request from one branch, and never one     *)
(* from another branch. So a call reads which are open, opens its own, and *)
(* reads again: of two calls the one that opened last always sees the      *)
(* other. The text of its pull request names what the first read found to  *)
(* be closed, and its answer what the second did. Every answer decides in  *)
(* the same way: a way back stays, the newest of several, and without one  *)
(* the oldest that goes forward. `section` closes its own for any          *)
(* `servers` that goes forward.                                            *)
(*                                                                         *)
(* A call may be gone after any step. Its caller got no answer, and calls  *)
(* again.                                                                  *)
(*                                                                         *)
(* Mode "right" is the script. The naive versions: "once" does not read    *)
(* again after it opened, and "others" has every call keep its own and     *)
(* close the others.                                                       *)
(*                                                                         *)
(* Left out: that one is merged or closed. It only takes one away.         *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Forwards,   \* branches of `servers`
    Backs,      \* branches of `servers --back`
    Sections,   \* branches of `section`
    MaxStops,   \* how many calls are gone midway
    Mode

Callers == Forwards \cup Backs \cup Sections
Movers == Forwards \cup Backs

VARIABLES
    number,     \* of the pull request open from each branch, 0 without one: a later one has a higher one
    at,         \* where each caller is
    saw,        \* what each caller that is about to open its own read first: the pull request's text names them
    close,      \* the pull requests that an answer said are to be closed
    stops

vars == <<number, at, saw, close, stops>>

TypeOK ==
    /\ number \in [Callers -> 0..5]
    /\ at \in [Callers -> {"idle", "open", "again", "done", "refused"}]
    /\ saw \in [Callers -> SUBSET Callers]
    /\ close \subseteq Callers
    /\ stops \in 0..MaxStops

Init ==
    /\ number = [c \in Callers |-> 0]
    /\ at = [c \in Callers |-> "idle"]
    /\ saw = [c \in Callers |-> {}]
    /\ close = {}
    /\ stops = 0

IsOpen(c) == number[c] # 0

(* The two change the same lines. *)
Clash(c, d) ==
    /\ c # d
    /\ \/ c \in Movers /\ d \in Movers
       \/ c \in Sections /\ d \in Forwards
       \/ c \in Forwards /\ d \in Sections

Others(c) == {d \in Callers: IsOpen(d) /\ Clash(c, d)}

(* Of these that move the servers, the one that stays. *)
Stays(open) ==
    IF open \cap Backs # {}
    THEN CHOOSE b \in open \cap Backs: \A d \in open \cap Backs: number[d] <= number[b]
    ELSE CHOOSE f \in open: \A d \in open: number[f] <= number[d]

(* The caller's own is open: whether another one is to be kept in its place. *)
Yields(c) ==
    IF c \in Sections THEN Others(c) # {} ELSE Stays((Others(c) \cap Movers) \cup {c}) # c

ToClose(c) ==
    IF Mode = "others" THEN Others(c)
    ELSE IF Yields(c) THEN {c} ELSE Others(c)

Goes(c, to) == at' = [at EXCEPT ![c] = to]

(* A way back never waits. One that goes forward does, unless its own is open and stays; so does `section`. *)
ReadsFirst(c) ==
    /\ at[c] = "idle"
    /\ LET waits == c \notin Backs /\ Others(c) \cap Movers # {} /\ (~IsOpen(c) \/ Yields(c))
       IN /\ Goes(c, IF waits THEN "refused" ELSE IF IsOpen(c) THEN "again" ELSE "open")
          /\ saw' = [saw EXCEPT ![c] = IF waits \/ IsOpen(c) THEN {} ELSE Others(c)]
          /\ close' = IF waits /\ IsOpen(c) THEN close \cup ToClose(c) ELSE close
    /\ UNCHANGED <<number, stops>>

(* From here on there is one from this branch, whoever opened it (ReleaseSection.tla). *)
Opens(c) ==
    /\ at[c] = "open"
    /\ number' = [number EXCEPT ![c] = 1 + CHOOSE n \in 0..5: /\ \E d \in Callers: number[d] = n
                                                             /\ \A d \in Callers: number[d] <= n]
    /\ saw' = [saw EXCEPT ![c] = {}]
    /\ close' = close \cup saw[c]
    /\ Goes(c, "again")
    /\ UNCHANGED stops

ReadsAgain(c) ==
    /\ at[c] = "again"
    /\ close' = IF Mode = "once" THEN close ELSE close \cup ToClose(c)
    /\ Goes(c, "done")
    /\ UNCHANGED <<number, saw, stops>>

Stops(c) ==
    /\ at[c] \in {"open", "again"}
    /\ stops < MaxStops
    /\ stops' = stops + 1
    /\ saw' = [saw EXCEPT ![c] = {}]
    /\ Goes(c, "idle")
    /\ UNCHANGED <<number, close>>

(* Somebody looks again later. *)
CallsAgain(c) == at[c] \in {"done", "refused"} /\ Goes(c, "idle") /\ UNCHANGED <<number, saw, close, stops>>

Next == \E c \in Callers: ReadsFirst(c) \/ Opens(c) \/ ReadsAgain(c) \/ Stops(c) \/ CallsAgain(c)

Spec == Init /\ [][Next]_vars

Answered(c) == at[c] \in {"done", "refused"}

(* What must never happen: of two that change the same lines, both callers have their answer, and nothing said to close one. *)
OneOfTwoIsToBeClosed ==
    \A c, d \in Callers:
        (IsOpen(c) /\ IsOpen(d) /\ Clash(c, d) /\ Answered(c) /\ Answered(d)) => (c \in close \/ d \in close)

(* Nor that answers close them all: the one that stays is named by none. *)
OneStays ==
    LET open == {c \in Movers: IsOpen(c)}
    IN open # {} => Stays(open) \notin close
=============================================================================
