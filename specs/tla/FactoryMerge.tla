---------------------------- MODULE FactoryMerge ----------------------------
(***************************************************************************)
(* The merger looks at one pull request and merges it                      *)
(* (tools/factory/merge.py), while others push to it and merge other pull  *)
(* requests. Each call to GitHub is a step of its own.                     *)
(*                                                                         *)
(* It reads which commit is the newest, then where main is, then what      *)
(* there is to know of the commit:                                         *)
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
(* CI ran on the commit joined with main as it was at the push, also when  *)
(* it is run again. When main has moved since and nothing else stands in   *)
(* the way, the merger runs commands on the two joined as they are now.    *)
(* These pass, or they fail or do not end in their time. Once they passed  *)
(* it looks at everything again, and merges when main is still where they  *)
(* saw it. If not it runs them once more, and no third time: the script    *)
(* ends, and is run again. It also ends when their time no longer fits.    *)
(*                                                                         *)
(* What is left: main can still move between the merger's last look and    *)
(* the merge. GitHub holds a merge to the pull request's commit, and not   *)
(* to main's.                                                              *)
(*                                                                         *)
(* Mode "right" is the script. The naive versions: "unnamed" merges        *)
(* without naming the commit, "once" does not look again after GitHub      *)
(* refused, and "stale" merges when the CI it waited for passed, on what   *)
(* the look before the wait said of the rest. "blind" never asks whether   *)
(* main moved, and "hasty" merges right after the commands, without a new  *)
(* look.                                                                   *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Commits,    \* how many commits the pull request gets at most, the first one included
    Stops,      \* how often stop-all is opened at most
    Moves,      \* how many other pull requests are merged at most
    Mode

VARIABLES
    head,       \* the pull request's newest commit, numbered in the order of the pushes
    ci,         \* of each commit: "runs", "passed" or "failed"
    ok,         \* the commits that QA and the reviewer passed
    stop,       \* whether an issue with stop-all is open, or a label on the pull request says it is another agent's
    stops,      \* how often one was opened
    tip,        \* where main is: how many others were merged
    joined,     \* of each commit: the main its CI was joined with
    merger,     \* where the merger is: "look", "read", "ask", "wait", "run", "merge" or "over"
    saw,        \* the commit it read as the newest, or 0
    onto,       \* the main it read after that
    held,       \* the commit and the main whose join the commands passed in this run of the script, or None
    runs,       \* how often this run of the script started the commands
    late,       \* whether this run of the script waited for CI, so that the commands may no longer fit
    clear,      \* whether no stop was there when GitHub last answered the merger, the merge itself left out, or when
                \* the commands ended, if that was later
    main        \* the commit that main got, or 0

pull == <<head, ci, joined>>
script == <<held, runs, late>>
vars == <<pull, ok, stop, stops, tip, merger, saw, onto, script, clear, main>>

None == <<0, 0>>

May(c) == ci[c] = "passed" /\ c \in ok

(* The commit joined with that main passed, by CI or by the commands. *)
Passed(c, m) == (ci[c] = "passed" /\ joined[c] = m) \/ held = <<c, m>>

TypeOK ==
    /\ head \in 1..Commits
    /\ ci \in [1..Commits -> {"runs", "passed", "failed"}]
    /\ ok \subseteq 1..Commits
    /\ stop \in BOOLEAN
    /\ stops \in 0..Stops
    /\ tip \in 0..Moves
    /\ joined \in [1..Commits -> 0..Moves]
    /\ merger \in {"look", "read", "ask", "wait", "run", "merge", "over"}
    /\ saw \in 0..Commits
    /\ onto \in 0..Moves
    /\ held \in {None} \cup ((1..Commits) \X (0..Moves))
    /\ runs \in 0..2
    /\ late \in BOOLEAN
    /\ clear \in BOOLEAN
    /\ main \in 0..Commits

Init ==
    /\ head = 1
    /\ ci = [c \in 1..Commits |-> "runs"]
    /\ ok = {}
    /\ stop = FALSE
    /\ stops = 0
    /\ tip = 0
    /\ joined = [c \in 1..Commits |-> 0]
    /\ merger = "look"
    /\ saw = 0
    /\ onto = 0
    /\ held = None
    /\ runs = 0
    /\ late = FALSE
    /\ clear = FALSE
    /\ main = 0

(* What others do. *)

Push ==
    /\ main = 0
    /\ head < Commits
    /\ head' = head + 1
    /\ joined' = [joined EXCEPT ![head'] = tip]
    /\ UNCHANGED <<ci, ok, stop, stops, tip, merger, saw, onto, script, clear, main>>

(* CI ends, or is run again after it failed: with the main it had. *)
Run(c) ==
    /\ main = 0
    /\ c <= head
    /\ \/ ci[c] = "runs" /\ \E end \in {"passed", "failed"}: ci' = [ci EXCEPT ![c] = end]
       \/ ci[c] = "failed" /\ ci' = [ci EXCEPT ![c] = "runs"]
    /\ UNCHANGED <<head, joined, ok, stop, stops, tip, merger, saw, onto, script, clear, main>>

Pass ==
    /\ main = 0
    /\ ok' = ok \cup {head}
    /\ UNCHANGED <<pull, stop, stops, tip, merger, saw, onto, script, clear, main>>

Open ==
    /\ ~stop
    /\ stops < Stops
    /\ stop' = TRUE
    /\ stops' = stops + 1
    /\ UNCHANGED <<pull, ok, tip, merger, saw, onto, script, clear, main>>

Close ==
    /\ stop
    /\ stop' = FALSE
    /\ UNCHANGED <<pull, ok, stops, tip, merger, saw, onto, script, clear, main>>

(* Another pull request is merged. *)
Move ==
    /\ main = 0
    /\ tip < Moves
    /\ tip' = tip + 1
    /\ UNCHANGED <<pull, ok, stop, stops, merger, saw, onto, script, clear, main>>

(* What the merger does. What it hands on, repairs or stops at comes back to it in the end: it looks again. *)

(* This run of the script ends, and the next one begins. *)
Again ==
    /\ merger' = "look"
    /\ held' = None
    /\ runs' = 0
    /\ late' = FALSE

Look ==
    /\ merger = "look"
    /\ saw' = head
    /\ merger' = "read"
    /\ UNCHANGED <<pull, ok, stop, stops, tip, onto, script, clear, main>>

Read ==
    /\ merger = "read"
    /\ onto' = tip
    /\ merger' = "ask"
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, script, clear, main>>

(* CI is asked for by the commit, the verdicts by the pull request. *)
Ask ==
    /\ merger = "ask"
    /\ \E about \in {saw, head}:
        IF stop \/ about \notin ok \/ ci[saw] = "failed" THEN Again
        ELSE IF ci[saw] = "runs" THEN merger' = "wait" /\ UNCHANGED script
        ELSE IF Passed(saw, onto) \/ Mode = "blind" THEN merger' = "merge" /\ UNCHANGED script
        ELSE \/ runs < 2 /\ merger' = "run" /\ UNCHANGED script
             \/ (runs > 0 \/ late) /\ Again
    /\ clear' = ~stop
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, main>>

(* An answer that CI still runs changes nothing, so it is no step here. *)
Hear ==
    /\ merger = "wait"
    /\ ci[saw] # "runs"
    /\ merger' = IF Mode = "stale" /\ ci[saw] = "passed" THEN "merge" ELSE "look"
    /\ late' = TRUE
    /\ clear' = ~stop
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, held, runs, main>>

(* The ten minutes are over: nothing is merged, and the merger runs the script again. *)
GiveUp ==
    /\ merger = "wait"
    /\ Again
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, clear, main>>

(* The commands on the commit it saw, joined with the main it read. *)
Good ==
    /\ merger = "run"
    /\ held' = <<saw, onto>>
    /\ runs' = runs + 1
    /\ merger' = IF Mode = "hasty" THEN "merge" ELSE "look"
    /\ clear' = ~stop
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, late, main>>

(* They failed, or did not end in their time. *)
Bad ==
    /\ merger = "run"
    /\ Again
    /\ clear' = ~stop
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, main>>

Merge ==
    /\ merger = "merge"
    /\ IF Mode = "unnamed" \/ head = saw
        THEN main' = head /\ merger' = "over"
        ELSE main' = main /\ merger' = (IF Mode = "once" THEN "over" ELSE "look")
    /\ UNCHANGED <<pull, ok, stop, stops, tip, saw, onto, script, clear>>

Next ==
    \/ Push \/ Pass \/ Open \/ Close \/ Move
    \/ \E c \in 1..Commits: Run(c)
    \/ Look \/ Read \/ Ask \/ Hear \/ GiveUp \/ Good \/ Bad \/ Merge

(* Only the merger has to go on: a push, an end of CI, a verdict, a stop-all or another merge may come or not. The commands
   may fail or hang any number of times. That a join passes means that they pass on it in the end. *)
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Look) /\ WF_vars(Read) /\ WF_vars(Ask) /\ WF_vars(Hear) /\ WF_vars(GiveUp) /\ WF_vars(Merge)
    /\ WF_vars(Good \/ Bad) /\ SF_vars(Good)

(* What must never happen: main gets another commit than the one looked at and allowed. *)
OnlyWhatItLookedAt == main # 0 => main = saw /\ May(main)

(* What goes in passed, by CI or by the commands, joined with the main that the merger's last look saw. *)
OnlyWhatPassedJoined == main # 0 => Passed(main, onto)

(* Nor does it get one past a stop that was there at the merger's last question: one that came during the wait, or while
   the commands ran, counts. *)
NeverPastAStop == main # 0 => clear

(* What must happen in the end: one that may merge, and whose join with main passes, is merged once both stop changing,
   while no stop-all is open. *)
Merged == ~<>[](main = 0 /\ May(head) /\ ~stop)
=============================================================================
