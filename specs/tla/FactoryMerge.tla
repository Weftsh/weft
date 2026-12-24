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
(* happens some time after its push or never. A push cancels the CI of the *)
(* commits before it, which reads as failed, and a failed CI may be run    *)
(* again.                                                                  *)
(*                                                                         *)
(* When only CI is missing, the merger waits and asks for nothing but the  *)
(* CI of the commit it saw. Once that has ended, whichever way, or after   *)
(* about ten minutes, it looks at everything again.                        *)
(*                                                                         *)
(* Mode "right" is the script. The naive versions: "unnamed" merges        *)
(* without naming the commit, "once" does not look again after GitHub      *)
(* refused, and "stale" merges when the CI it waited for passed, on what   *)
(* the look before the wait said of the rest.                              *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Commits,    \* how many commits the pull request gets at most, the first one included
    Stops,      \* how often stop-all is opened at most
    Mode

VARIABLES
    head,       \* the pull request's newest commit, numbered in the order of the pushes
    ci,         \* of each commit: "runs", "passed" or "failed"
    ok,         \* the commits that QA and the reviewer passed
    stop,       \* whether an issue with stop-all is open, or a label on the pull request says it is another agent's
    stops,      \* how often one was opened
    merger,     \* where the merger is: "look", "ask", "wait", "merge" or "over"
    saw,        \* the commit it read as the newest, or 0
    clear,      \* whether no stop was there when GitHub last answered the merger, the merge itself left out
    main        \* the commit that main got, or 0

vars == <<head, ci, ok, stop, stops, merger, saw, clear, main>>

May(c) == ci[c] = "passed" /\ c \in ok

TypeOK ==
    /\ head \in 1..Commits
    /\ ci \in [1..Commits -> {"runs", "passed", "failed"}]
    /\ ok \subseteq 1..Commits
    /\ stop \in BOOLEAN
    /\ stops \in 0..Stops
    /\ merger \in {"look", "ask", "wait", "merge", "over"}
    /\ saw \in 0..Commits
    /\ clear \in BOOLEAN
    /\ main \in 0..Commits

Init ==
    /\ head = 1
    /\ ci = [c \in 1..Commits |-> "runs"]
    /\ ok = {}
    /\ stop = FALSE
    /\ stops = 0
    /\ merger = "look"
    /\ saw = 0
    /\ clear = FALSE
    /\ main = 0

(* What others do. *)

Push ==
    /\ main = 0
    /\ head < Commits
    /\ head' = head + 1
    /\ UNCHANGED <<ci, ok, stop, stops, merger, saw, clear, main>>

(* CI ends, or is run again after it failed. *)
Run(c) ==
    /\ main = 0
    /\ c <= head
    /\ \/ ci[c] = "runs" /\ \E end \in {"passed", "failed"}: ci' = [ci EXCEPT ![c] = end]
       \/ ci[c] = "failed" /\ ci' = [ci EXCEPT ![c] = "runs"]
    /\ UNCHANGED <<head, ok, stop, stops, merger, saw, clear, main>>

Pass ==
    /\ main = 0
    /\ ok' = ok \cup {head}
    /\ UNCHANGED <<head, ci, stop, stops, merger, saw, clear, main>>

Open ==
    /\ ~stop
    /\ stops < Stops
    /\ stop' = TRUE
    /\ stops' = stops + 1
    /\ UNCHANGED <<head, ci, ok, merger, saw, clear, main>>

Close ==
    /\ stop
    /\ stop' = FALSE
    /\ UNCHANGED <<head, ci, ok, stops, merger, saw, clear, main>>

(* What the merger does. What it hands on, repairs or stops at comes back to it in the end: it looks again. *)

Look ==
    /\ merger = "look"
    /\ saw' = head
    /\ merger' = "ask"
    /\ UNCHANGED <<head, ci, ok, stop, stops, clear, main>>

(* CI is asked for by the commit, the verdicts by the pull request. *)
Ask ==
    /\ merger = "ask"
    /\ \E about \in {saw, head}:
        merger' = IF stop \/ about \notin ok \/ ci[saw] = "failed" THEN "look"
                  ELSE IF ci[saw] = "runs" THEN "wait" ELSE "merge"
    /\ clear' = ~stop
    /\ UNCHANGED <<head, ci, ok, stop, stops, saw, main>>

(* An answer that CI still runs changes nothing, so it is no step here. *)
Hear ==
    /\ merger = "wait"
    /\ ci[saw] # "runs"
    /\ merger' = IF Mode = "stale" /\ ci[saw] = "passed" THEN "merge" ELSE "look"
    /\ clear' = ~stop
    /\ UNCHANGED <<head, ci, ok, stop, stops, saw, main>>

(* The ten minutes are over: nothing is merged, and the merger runs the script again. *)
GiveUp ==
    /\ merger = "wait"
    /\ merger' = "look"
    /\ UNCHANGED <<head, ci, ok, stop, stops, saw, clear, main>>

Merge ==
    /\ merger = "merge"
    /\ IF Mode = "unnamed" \/ head = saw
        THEN main' = head /\ merger' = "over"
        ELSE main' = main /\ merger' = (IF Mode = "once" THEN "over" ELSE "look")
    /\ UNCHANGED <<head, ci, ok, stop, stops, saw, clear>>

Next ==
    \/ Push \/ Pass \/ Open \/ Close
    \/ \E c \in 1..Commits: Run(c)
    \/ Look \/ Ask \/ Hear \/ GiveUp \/ Merge

(* Only the merger has to go on: a push, an end of CI, a verdict or a stop-all may come or not. *)
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Look) /\ WF_vars(Ask) /\ WF_vars(Hear) /\ WF_vars(GiveUp) /\ WF_vars(Merge)

(* What must never happen: main gets another commit than the one looked at and allowed. *)
OnlyWhatItLookedAt == main # 0 => main = saw /\ May(main)

(* Nor does it get one past a stop that was there at the merger's last question: one that came during the wait counts. *)
NeverPastAStop == main # 0 => clear

(* What must happen in the end: one that may merge and stops changing is merged, while no stop-all is open. *)
Merged == ~<>[](main = 0 /\ May(head) /\ ~stop)
=============================================================================
