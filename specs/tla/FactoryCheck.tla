---------------------------- MODULE FactoryCheck ----------------------------
(***************************************************************************)
(* The check `factory` of one pull request (.github/workflows/factory.yml, *)
(* tools/factory-check.sh) while labels go on and off it and it is pushed  *)
(* to.                                                                     *)
(*                                                                         *)
(* Each label that goes on or off, and each push, is an event, which holds *)
(* the labels as they were when it was sent. GitHub starts a run for each, *)
(* some time later and in any order, and holds a merge by the newest run   *)
(* of the commit: the one that started last.                               *)
(*                                                                         *)
(* A run whose event has `review-pass`, or took it off, is the check. Any  *)
(* other asks GitHub for the labels as they are now, and is the check when *)
(* `review-pass` is on. The check then runs the script, which asks for     *)
(* itself.                                                                 *)
(*                                                                         *)
(* Mode "right" is the workflow. The others: "event" goes by the event     *)
(* alone, as it was; "strict" ends its question red when GitHub does not   *)
(* answer; "unjudged" has the answer in the name and not in what lets the  *)
(* steps run; "always" is the check from the first push on.                *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS
    Pushes,     \* how many commits come after the first one at most
    Passes,     \* how often `review-pass` goes on or off at most
    Others,     \* how often another label does at most
    Mode

VARIABLES
    head,       \* the pull request's newest commit, numbered in the order of the pushes
    on,         \* whether `review-pass` is on
    passes,     \* how often it went on or off
    others,     \* how often another label did
    due,        \* the events GitHub has not started a run for yet
    runs        \* the runs, in the order they started

vars == <<head, on, passes, others, due, runs>>

Commits == 1..(Pushes + 1)
Events == [commit: Commits, had: BOOLEAN, what: {"push", "pass", "other"},
           at: 1..(1 + Pushes + Passes + Others)]
Answers == {"unasked", "on", "off", "none"}
Names == {"no check", "factory", "not there yet"}
Results == {"runs", "green", "red"}

TypeOK ==
    /\ head \in Commits
    /\ on \in BOOLEAN
    /\ passes \in 0..Passes
    /\ others \in 0..Others
    /\ due \subseteq Events
    /\ \A i \in DOMAIN runs:
        runs[i] \in [commit: Commits, says: BOOLEAN, look: Answers, lookRed: BOOLEAN, name: Names, result: Results, judged: BOOLEAN]

(* How many events there were: it tells two of the same kind apart. *)
Sent == head + passes + others

Event(what) == [commit |-> head', had |-> on', what |-> what, at |-> Sent']

Init ==
    /\ head = 1
    /\ on = FALSE
    /\ passes = 0
    /\ others = 0
    /\ due = {[commit |-> 1, had |-> FALSE, what |-> "push", at |-> 1]}
    /\ runs = <<>>

(* What people and agents do. *)

Push ==
    /\ head <= Pushes
    /\ head' = head + 1
    /\ UNCHANGED <<on, passes, others, runs>>
    /\ due' = due \cup {Event("push")}

Pass ==
    /\ passes < Passes
    /\ on' = ~on
    /\ passes' = passes + 1
    /\ UNCHANGED <<head, others, runs>>
    /\ due' = due \cup {Event("pass")}

Other ==
    /\ others < Others
    /\ others' = others + 1
    /\ UNCHANGED <<head, on, passes, runs>>
    /\ due' = due \cup {Event("other")}

(* What GitHub and the workflow do. *)

(* The event has `review-pass`, or is about it. *)
Says(event) == event.had \/ event.what = "pass"
Asks(run) == ~run.says /\ Mode \notin {"event", "always"}

(* A run has its check's name once nothing is left to ask: from its start, or from GitHub's answer. A check that is not
   there yet does nothing, and is over at once. *)
Called(run) ==
    IF run.says \/ run.look = "on" \/ Mode = "always"
    THEN [run EXCEPT !.name = "factory"]
    ELSE [run EXCEPT !.name = "not there yet", !.result = "green"]

Start ==
    /\ \E event \in due:
        LET run == [commit |-> event.commit, says |-> Says(event), look |-> "unasked",
                    lookRed |-> FALSE, name |-> "no check", result |-> "runs", judged |-> FALSE]
        IN /\ due' = due \ {event}
           /\ runs' = Append(runs, IF Asks(run) THEN run ELSE Called(run))
    /\ UNCHANGED <<head, on, passes, others>>

(* The job `look`: GitHub answers with the labels as they are now, or not at all. *)
Look(i) ==
    /\ Asks(runs[i])
    /\ runs[i].look = "unasked"
    /\ \E answer \in {IF on THEN "on" ELSE "off", "none"}:
        runs' = [runs EXCEPT ![i] =
                    Called([@ EXCEPT !.look = answer, !.lookRed = (answer = "none" /\ Mode = "strict")])]
    /\ UNCHANGED <<head, on, passes, others, due>>

(* THROUGH: whether the steps of the job run. *)
Through(run) == Mode = "unjudged" => run.says

(* The script asks for the labels itself. That QA and the reviewer passed the commit is taken as given. *)
Judge(i) ==
    /\ runs[i].name = "factory"
    /\ runs[i].result = "runs"
    /\ runs' = [runs EXCEPT ![i].judged = Through(runs[i]),
                            ![i].result = IF Through(runs[i]) /\ ~on THEN "red" ELSE "green"]
    /\ UNCHANGED <<head, on, passes, others, due>>

Work == \E i \in DOMAIN runs: Look(i) \/ Judge(i)

Next == Push \/ Pass \/ Other \/ Start \/ Work

(* A push or a label may come or not. A run starts for each in the end, and ends. *)
Spec == Init /\ [][Next]_vars /\ WF_vars(Start) /\ WF_vars(Work)

(* What GitHub holds a merge by. *)

Of(commit) == {i \in DOMAIN runs: runs[i].commit = commit}
Newest(set) == CHOOSE i \in set: \A j \in set: j <= i
Held == runs[Newest(Of(head))]
MayMerge == Of(head) # {} /\ Held.name = "factory" /\ Held.result = "green"

(* What must never happen. *)

(* A check called `factory` is green and the script did not run, or it ran in another. *)
GreenIsJudged ==
    \A i \in DOMAIN runs:
        /\ runs[i].name = "factory" /\ runs[i].result = "green" => runs[i].judged
        /\ runs[i].judged => runs[i].name = "factory"

(* The check is there before `review-pass` ever was: red from the first push, it holds up whoever waits for green. *)
NotThereBefore == passes = 0 => \A i \in DOMAIN runs: runs[i].name # "factory"

(* Whoever counts red jobs takes a question without an answer for a CI that failed. *)
NoAnswerIsNotRed == \A i \in DOMAIN runs: ~runs[i].lookRed

(* A run whose event says it is the check asks for nothing first. *)
AsksOnlyWithout == \A i \in DOMAIN runs: runs[i].says => runs[i].look = "unasked"

(* What must happen in the end, once the labels and the commits stay: with `review-pass` on, the newest run is the check
   and green, unless GitHub did not answer its question. With it off, nothing merges. *)
Settles == <>[](IF on THEN MayMerge \/ (Of(head) # {} /\ Held.look = "none") ELSE ~MayMerge)
=============================================================================
