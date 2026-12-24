----------------------------- MODULE BuildTime -----------------------------
(***************************************************************************)
(* The clean builds of one pull request (.github/workflows/build-time.yml) *)
(* while it is pushed to and labels go on and off it, and what the merger  *)
(* and the fixer read of them (ci() in tools/factory/merge.py, checked()   *)
(* in tools/factory/brief.py).                                             *)
(*                                                                         *)
(* A push, and the sign-off's label going on or off, start the builds      *)
(* again and end the run that is going. Every other label changes nothing  *)
(* they build: the factory puts several on each pull request.              *)
(*                                                                         *)
(* GitHub ends the run that is going first, and the one in its place shows *)
(* some time later: in between, a cancelled run is the newest.             *)
(*                                                                         *)
(* Mode "right" is the workflow and the script. The naive versions: "main" *)
(* is as both were, "counts" has the new workflow and a merger that takes  *)
(* every cancelled run for a failed one, "skip" leaves the job out for     *)
(* another label by an `if`, in the same concurrency group, and "hides"    *)
(* gives that label a group of its own, but the left out run keeps the     *)
(* name of the builds.                                                     *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS
    Pushes,     \* how many commits come after the first one at most
    Signs,      \* how often the sign-off's label goes on or off at most
    Others,     \* how often another label does at most
    Mode

VARIABLES
    head,       \* the pull request's newest commit, numbered in the order of the pushes
    slow,       \* the commits that build too slowly: they pass only when signed off
    signed,     \* whether the sign-off's label is on
    signs,      \* how often it went on or off
    others,     \* how often another label did
    due,        \* the events GitHub has not started a run for yet, the oldest first
    runs        \* the runs with the name of the builds, in the order they showed

vars == <<head, slow, signed, signs, others, due, runs>>

Commits == 1..(Pushes + 1)
Events == [commit: Commits, signed: BOOLEAN, what: {"push", "sign", "other"}]
States == {"runs", "passed", "failed", "cancelled", "skipped"}

TypeOK ==
    /\ head \in Commits
    /\ slow \subseteq Commits
    /\ signed \in BOOLEAN
    /\ signs \in 0..Signs
    /\ others \in 0..Others
    /\ \A i \in DOMAIN due: due[i] \in Events
    /\ \A i \in DOMAIN runs: runs[i] \in [commit: Commits, signed: BOOLEAN, state: States]

(* What a run says once its builds are over. *)
Outcome(commit, with) == IF commit \in slow /\ ~with THEN "failed" ELSE "passed"

Event(what) == [commit |-> head', signed |-> signed', what |-> what]

Init ==
    /\ head = 1
    /\ slow \in SUBSET Commits
    /\ signed = FALSE
    /\ signs = 0
    /\ others = 0
    /\ due = <<[commit |-> 1, signed |-> FALSE, what |-> "push"]>>
    /\ runs = <<>>

(* What people and agents do. *)

Push ==
    /\ head <= Pushes
    /\ head' = head + 1
    /\ UNCHANGED <<slow, signed, signs, others, runs>>
    /\ due' = Append(due, Event("push"))

Sign ==
    /\ signs < Signs
    /\ signed' = ~signed
    /\ signs' = signs + 1
    /\ UNCHANGED <<head, slow, others, runs>>
    /\ due' = Append(due, Event("sign"))

Other ==
    /\ others < Others
    /\ others' = others + 1
    /\ UNCHANGED <<head, slow, signed, signs, runs>>
    /\ due' = Append(due, Event("other"))

(* What GitHub does. *)

Builds(event) == event.what # "other" \/ Mode = "main"
SameGroup(event) == event.what # "other" \/ Mode \in {"main", "skip"}
Going == {i \in DOMAIN runs: runs[i].state = "runs"}

(* The oldest event's run is in the group of one that is going, which ends. *)
Cancel ==
    /\ due # <<>>
    /\ SameGroup(Head(due))
    /\ \E i \in Going: runs' = [runs EXCEPT ![i].state = "cancelled"]
    /\ UNCHANGED <<head, slow, signed, signs, others, due>>

(* A run for another label has another name, so it is none of `runs`, but where it hides them. *)
Start ==
    /\ due # <<>>
    /\ SameGroup(Head(due)) => Going = {}
    /\ LET event == Head(due)
           run(state) == [commit |-> event.commit, signed |-> event.signed, state |-> state]
       IN runs' = IF Builds(event) THEN Append(runs, run("runs"))
                  ELSE IF Mode = "hides" THEN Append(runs, run("skipped"))
                  ELSE runs
    /\ due' = Tail(due)
    /\ UNCHANGED <<head, slow, signed, signs, others>>

Finish ==
    /\ \E i \in Going: runs' = [runs EXCEPT ![i].state = Outcome(runs[i].commit, runs[i].signed)]
    /\ UNCHANGED <<head, slow, signed, signs, others, due>>

Next == Push \/ Sign \/ Other \/ Cancel \/ Start \/ Finish

(* A push or a label may come or not. What GitHub was asked for it does in the end. *)
Spec == Init /\ [][Next]_vars /\ WF_vars(Cancel) /\ WF_vars(Start) /\ WF_vars(Finish)

(* What is read of the newest commit. *)

Of(commit) == {i \in DOMAIN runs: runs[i].commit = commit}
Newest(set) == CHOOSE i \in set: \A j \in set: j <= i

(* ci(): whether the merger takes the commit's CI for failed. *)
Failed ==
    \E i \in Of(head):
        \/ runs[i].state = "failed"
        \/ runs[i].state = "cancelled" /\ (Mode \in {"main", "counts"} \/ i = Newest(Of(head)))

(* checked(): what the fixer is told of the builds, the newest run of the name. *)
Told == runs[Newest(Of(head))].state

(* What must never happen: a commit counts as failed though no build of it failed and none is on its way. *)
OnlyAFailureFails ==
    Failed =>
        \/ \E i \in Of(head): runs[i].state = "failed"
        \/ \E i \in DOMAIN due: due[i].commit = head /\ due[i].what # "other"

(* A label that changes nothing they build starts no builds. *)
NoBuildForNothing ==
    Len(SelectSeq(runs, LAMBDA run: run.state # "skipped")) <= head + signs

(* What a build of the newest commit says is not hidden by a run that built nothing. *)
NothingHidden == Of(head) # {} => Told # "skipped"

(* What must happen in the end: the newest build is of the newest commit, with the labels it has, and has ended. *)
Answered == <>[](Of(head) # {} /\ Told = Outcome(head, signed))
=============================================================================
