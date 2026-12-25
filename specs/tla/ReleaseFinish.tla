--------------------------- MODULE ReleaseFinish ---------------------------
(***************************************************************************)
(* The comment that a release is out, on each issue it closed, written by  *)
(* several calls of tools/factory/release.py at once (finish). Each call   *)
(* to GitHub is a step of its own, a call may be gone after any of them,   *)
(* and anybody may call again.                                             *)
(*                                                                         *)
(* A call reads which issues miss the comment. Then it takes those one by  *)
(* one, the lowest first: it looks at the issue again and passes over one  *)
(* that has the comment by then, writes its own, and reads the comments    *)
(* once more. When one was there before its own, another call is at work:   *)
(* it deletes its own and stops unless that was the last issue, and the    *)
(* other one goes on.                                                      *)
(*                                                                         *)
(* The first reading is one step here. A later comment only adds an issue  *)
(* to what is missing, and the second look passes over that one.           *)
(*                                                                         *)
(* Mode "right" is the script. The naive versions: "blind" does not look   *)
(* again before it writes, "trusting" not after it wrote, "any" deletes    *)
(* its own when there is another, whichever was first, and "stays" goes on *)
(* after it deleted its own.                                               *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Callers,
    Issues,     \* their numbers
    MaxStops,   \* how many calls are gone midway
    Mode

VARIABLES
    comments,   \* on each issue the numbers of those there are: GitHub gives a later one a higher number
    made,       \* on each issue how many were ever written
    at,         \* where each caller is
    missing,    \* the issues each caller has still to write on
    own,        \* the number of the comment each caller wrote last
    had,        \* whether the issue had the comment when the caller looked again
    seconds,    \* on how many issues that had the comment this call wrote another
    late,       \* a call wrote on an issue that had the comment when it looked again
    left,       \* how many calls were gone between writing and the look after it, or the deleting
    stops

vars == <<comments, made, at, missing, own, had, seconds, late, left, stops>>

TypeOK ==
    /\ \A i \in Issues: comments[i] \subseteq 1..made[i]
    /\ made \in [Issues -> Nat]
    /\ at \in [Callers -> {"idle", "look", "write", "after", "delete", "gave way", "done"}]
    /\ missing \in [Callers -> SUBSET Issues]
    /\ own \in [Callers -> Nat]
    /\ had \in [Callers -> BOOLEAN]
    /\ seconds \in [Callers -> Nat]
    /\ late \in BOOLEAN
    /\ left \in 0..MaxStops /\ stops \in 0..MaxStops

Init ==
    /\ comments = [i \in Issues |-> {}] /\ made = [i \in Issues |-> 0]
    /\ at = [c \in Callers |-> "idle"]
    /\ missing = [c \in Callers |-> {}]
    /\ own = [c \in Callers |-> 0]
    /\ had = [c \in Callers |-> FALSE]
    /\ seconds = [c \in Callers |-> 0]
    /\ late = FALSE /\ left = 0 /\ stops = 0

Goes(c, to) == at' = [at EXCEPT ![c] = to]

(* The issue a caller is at. *)
On(c) == CHOOSE i \in missing[c]: \A j \in missing[c]: i <= j

(* It is through with the issue it is at. *)
GoesOn(c) ==
    /\ missing' = [missing EXCEPT ![c] = @ \ {On(c)}]
    /\ Goes(c, IF missing[c] = {On(c)} THEN "done" ELSE "look")

Reads(c) ==
    /\ at[c] = "idle"
    /\ LET none == {i \in Issues: comments[i] = {}} IN
        /\ missing' = [missing EXCEPT ![c] = none]
        /\ Goes(c, IF none = {} THEN "done" ELSE "look")
    /\ UNCHANGED <<comments, made, own, had, seconds, late, left, stops>>

Looks(c) ==
    /\ at[c] = "look"
    /\ had' = [had EXCEPT ![c] = comments[On(c)] # {}]
    /\ IF comments[On(c)] # {} /\ Mode # "blind"
       THEN GoesOn(c)
       ELSE Goes(c, "write") /\ UNCHANGED missing
    /\ UNCHANGED <<comments, made, own, seconds, late, left, stops>>

Writes(c) ==
    /\ at[c] = "write"
    /\ LET i == On(c) IN
        /\ made' = [made EXCEPT ![i] = @ + 1]
        /\ comments' = [comments EXCEPT ![i] = @ \cup {made[i] + 1}]
        /\ own' = [own EXCEPT ![c] = made[i] + 1]
        /\ seconds' = [seconds EXCEPT ![c] = IF comments[i] = {} THEN @ ELSE @ + 1]
    /\ late' = (late \/ had[c])
    /\ IF Mode = "trusting" THEN GoesOn(c) ELSE Goes(c, "after") /\ UNCHANGED missing
    /\ UNCHANGED <<had, left, stops>>

LooksAfter(c) ==
    /\ at[c] = "after"
    /\ LET others == comments[On(c)] \ {own[c]} IN
        IF \E n \in others: n < own[c] \/ Mode = "any"
        THEN Goes(c, "delete") /\ UNCHANGED missing
        ELSE GoesOn(c)
    /\ UNCHANGED <<comments, made, own, had, seconds, late, left, stops>>

Deletes(c) ==
    /\ at[c] = "delete"
    /\ comments' = [comments EXCEPT ![On(c)] = @ \ {own[c]}]
    /\ IF Mode = "stays" \/ missing[c] = {On(c)}
       THEN GoesOn(c)
       ELSE Goes(c, "gave way") /\ missing' = [missing EXCEPT ![c] = {}]
    /\ UNCHANGED <<made, own, had, seconds, late, left, stops>>

(* What a call knew goes with it. *)
Forgets(c) ==
    /\ own' = [own EXCEPT ![c] = 0]
    /\ had' = [had EXCEPT ![c] = FALSE]
    /\ seconds' = [seconds EXCEPT ![c] = 0]

(* Also after one that ended well. *)
CallsAgain(c) ==
    /\ at[c] \in {"gave way", "done"}
    /\ Goes(c, "idle")
    /\ Forgets(c)
    /\ UNCHANGED <<comments, made, missing, late, left, stops>>

Stops(c) ==
    /\ at[c] \in {"look", "write", "after", "delete"}
    /\ stops < MaxStops
    /\ stops' = stops + 1
    /\ left' = IF at[c] \in {"after", "delete"} THEN left + 1 ELSE left
    /\ missing' = [missing EXCEPT ![c] = {}]
    /\ Goes(c, "idle")
    /\ Forgets(c)
    /\ UNCHANGED <<comments, made, late>>

Acts(c) ==
    \/ Reads(c) \/ Looks(c) \/ Writes(c) \/ LooksAfter(c) \/ Deletes(c) \/ CallsAgain(c)

Next == \E c \in Callers: Acts(c) \/ Stops(c)

Spec == Init /\ [][Next]_vars /\ \A c \in Callers: WF_vars(Acts(c))

Told(i) == comments[i] # {}

RECURSIVE Spare(_)
Spare(some) ==
    IF some = {} THEN 0
    ELSE LET i == CHOOSE i \in some: TRUE IN
        (IF Told(i) THEN Cardinality(comments[i]) - 1 ELSE 0) + Spare(some \ {i})

(* What must never happen. *)
DoneIsTold == \A c \in Callers: at[c] = "done" => \A i \in Issues: Told(i)
StaysTold == \A i \in Issues: made[i] > 0 => Told(i)
OnlyAtOnce == ~late
OneAtMost == \A c \in Callers: seconds[c] <= 1
(* A second comment that stays is that of a call which was gone before it could delete it. *)
NoneSpare == Spare(Issues) <= left + Cardinality({c \in Callers: at[c] \in {"after", "delete"}})

(* What must happen in the end, whichever calls were gone midway. *)
AllTold == <>[](\A i \in Issues: Told(i))
=============================================================================
