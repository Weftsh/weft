---------------------------- MODULE FactoryMerge ----------------------------
(***************************************************************************)
(* The merger looks at one pull request and merges it                      *)
(* (tools/factory/merge.py), while others push to it. Each call to GitHub  *)
(* is a step of its own.                                                   *)
(*                                                                         *)
(* It reads which commit is the newest, then what there is to know of it:  *)
(* CI, the verdicts, the files. Some of that is asked by the pull          *)
(* request's number and not by the commit, so after a push in between it   *)
(* is about the newer one. When all of it says yes it asks GitHub to merge *)
(* and names the commit it read first. GitHub refuses that when the pull   *)
(* request's newest commit is another one by then, and the merger looks    *)
(* again.                                                                  *)
(*                                                                         *)
(* A commit may merge once CI, QA and the reviewer passed it, which        *)
(* happens some time after its push or never.                              *)
(*                                                                         *)
(* Mode "right" is the script. The naive versions: "unnamed" merges        *)
(* without naming the commit, and "once" does not look again after GitHub  *)
(* refused.                                                                *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Commits,    \* how many commits the pull request gets at most, the first one included
    Stops,      \* how often stop-all is opened at most
    Mode

VARIABLES
    head,       \* the pull request's newest commit, numbered in the order of the pushes
    may,        \* the commits that passed everything
    stop,       \* whether an issue with stop-all is open
    stops,      \* how often one was opened
    merger,     \* where the merger is: "look", "ask", "merge" or "over"
    saw,        \* the commit it read as the newest, or 0
    main        \* the commit that main got, or 0

vars == <<head, may, stop, stops, merger, saw, main>>

TypeOK ==
    /\ head \in 1..Commits
    /\ may \subseteq 1..Commits
    /\ stop \in BOOLEAN
    /\ stops \in 0..Stops
    /\ merger \in {"look", "ask", "merge", "over"}
    /\ saw \in 0..Commits
    /\ main \in 0..Commits

Init ==
    /\ head = 1
    /\ may = {}
    /\ stop = FALSE
    /\ stops = 0
    /\ merger = "look"
    /\ saw = 0
    /\ main = 0

(* What others do. *)

Push ==
    /\ main = 0
    /\ head < Commits
    /\ head' = head + 1
    /\ UNCHANGED <<may, stop, stops, merger, saw, main>>

Pass ==
    /\ main = 0
    /\ may' = may \cup {head}
    /\ UNCHANGED <<head, stop, stops, merger, saw, main>>

Open ==
    /\ ~stop
    /\ stops < Stops
    /\ stop' = TRUE
    /\ stops' = stops + 1
    /\ UNCHANGED <<head, may, merger, saw, main>>

Close ==
    /\ stop
    /\ stop' = FALSE
    /\ UNCHANGED <<head, may, stops, merger, saw, main>>

(* What the merger does. *)

Look ==
    /\ merger = "look"
    /\ saw' = head
    /\ merger' = "ask"
    /\ UNCHANGED <<head, may, stop, stops, main>>

Ask ==
    /\ merger = "ask"
    /\ \E about \in {saw, head}:
        merger' = IF about \in may /\ ~stop THEN "merge" ELSE "look"
    /\ UNCHANGED <<head, may, stop, stops, saw, main>>

Merge ==
    /\ merger = "merge"
    /\ IF Mode = "unnamed" \/ head = saw
        THEN main' = head /\ merger' = "over"
        ELSE main' = main /\ merger' = (IF Mode = "once" THEN "over" ELSE "look")
    /\ UNCHANGED <<head, may, stop, stops, saw>>

Next == Push \/ Pass \/ Open \/ Close \/ Look \/ Ask \/ Merge

(* Only the merger has to go on: a push, a verdict or a stop-all may come or not. *)
Spec == Init /\ [][Next]_vars /\ WF_vars(Look) /\ WF_vars(Ask) /\ WF_vars(Merge)

(* What must never happen: main gets another commit than the one looked at and allowed. *)
OnlyWhatItLookedAt == main # 0 => main = saw /\ main \in may

(* What must happen in the end: one that may merge and stops changing is merged, while no stop-all is open. *)
Merged == ~<>[](main = 0 /\ head \in may /\ ~stop)
=============================================================================
