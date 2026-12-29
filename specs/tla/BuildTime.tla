----------------------------- MODULE BuildTime -----------------------------
(***************************************************************************)
(* The clean builds of one pull request (.github/workflows/build-time.yml) *)
(* while it is pushed to and labels go on and off it, and what the merger  *)
(* and the fixer read of them (ci() in tools/factory/merge.py, checked()   *)
(* in tools/factory/brief.py). With other constants, its walk (walk.yml).  *)
(*                                                                         *)
(* A push, and the sign-off's label going on or off, start the builds      *)
(* again. Every other label changes nothing they build: the factory puts   *)
(* several on each pull request.                                           *)
(*                                                                         *)
(* GitHub starts the runs of two events in any order. One that starts ends *)
(* the one of the same commit that is going, and asks for the label as it  *)
(* is now, since its event may be the older one. The runs of an older      *)
(* commit are ended by a sweep (older-runs.yml, tools/factory/             *)
(* older_runs.py), which every run that starts asks for: one goes, one     *)
(* waits. It lists the runs that are going, and only then asks which       *)
(* commit is the newest.                                                   *)
(*                                                                         *)
(* GitHub ends the run that is going first, and the one in its place shows *)
(* some time later: in between, a cancelled run is the newest.             *)
(*                                                                         *)
(* Mode "right" is the workflows and the scripts. The naive versions:      *)
(* "order" has one group for the pull request and goes by the event, as it *)
(* was until #2184; "event" has the groups and the sweep, and goes by the  *)
(* event; "first" asks for the newest commit before it lists the runs.     *)
(* "main" is as all was before #758, "counts" has a merger that takes      *)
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
    Says,       \* which of the two GitHub sends an event for: TRUE that it went on, FALSE that it went off
    Mode

VARIABLES
    head,       \* the pull request's newest commit, numbered in the order of the pushes
    slow,       \* the commits that build too slowly: they pass only when signed off. All or none
    signed,     \* whether the sign-off's label is on
    signs,      \* how often it went on or off
    others,     \* how often another label did
    due,        \* how many of each event GitHub has not started a run for yet
    built,      \* how many runs with the name of the builds built something
    runs,       \* those runs in the order they showed, but for older commits' that are over: nobody reads them
    waits,      \* whether a sweep was asked for that has not begun
    sweep       \* the sweep that goes: whether it goes, and in "first" the commit it was told is the newest

vars == <<head, slow, signed, signs, others, due, built, runs, waits, sweep>>

Commits == 1..(Pushes + 1)
Events == [commit: Commits, signed: BOOLEAN, what: {"push", "sign", "other"}]
States == {"runs", "passed", "failed", "cancelled", "skipped"}
\* Whether it asked for the label as it is now. "lost": GitHub did not answer, and it goes by its event.
Asked == {"no", "yes", "lost"}
Idle == [goes |-> FALSE, newest |-> 0]

TypeOK ==
    /\ head \in Commits
    /\ slow \subseteq Commits
    /\ signed \in BOOLEAN
    /\ signs \in 0..Signs
    /\ others \in 0..Others
    /\ due \in [Events -> 0..(Pushes + Signs + Others + 1)]
    /\ built \in Nat
    /\ \A i \in DOMAIN runs:
        runs[i] \in [commit: Commits, signed: BOOLEAN, state: States, asked: Asked, listed: BOOLEAN]
    /\ waits \in BOOLEAN
    /\ sweep \in [goes: BOOLEAN, newest: Commits \cup {0}]

(* What a run says once its builds are over. *)
Outcome(commit, with) == IF commit \in slow /\ ~with THEN "failed" ELSE "passed"

(* An event more, with the commit and the label as they are now, which one for another label is not asked for. *)
Sent(what) == [due EXCEPT ![[commit |-> head', signed |-> signed' /\ what # "other", what |-> what]] = @ + 1]
Due == {event \in Events: due[event] > 0}

(* What the label was is nothing once a run is over, and neither is a run of an older commit. *)
Over(run, state) == [run EXCEPT !.state = state, !.signed = FALSE, !.listed = FALSE]
Read(all) == SelectSeq(all, LAMBDA run: run.state = "runs" \/ run.commit = head')

Init ==
    /\ head = 1
    /\ slow \in {{}, Commits}
    /\ signed = FALSE
    /\ signs = 0
    /\ others = 0
    /\ due = [event \in Events |-> IF event = [commit |-> 1, signed |-> FALSE, what |-> "push"] THEN 1 ELSE 0]
    /\ built = 0
    /\ runs = <<>>
    /\ waits = FALSE
    /\ sweep = Idle

(* What people and agents do. *)

Push ==
    /\ head <= Pushes
    /\ head' = head + 1
    /\ UNCHANGED <<slow, signed, signs, others, built, waits, sweep>>
    /\ runs' = Read(runs)
    /\ due' = Sent("push")

Sign ==
    /\ signs < Signs
    /\ signed' = ~signed
    /\ signs' = signs + 1
    /\ UNCHANGED <<head, slow, others, built, runs, waits, sweep>>
    /\ due' = IF signed' \in Says THEN Sent("sign") ELSE due

Other ==
    /\ others < Others
    /\ others' = others + 1
    /\ UNCHANGED <<head, slow, signed, signs, built, runs, waits, sweep>>
    /\ due' = Sent("other")

(* What GitHub does. *)

OneGroup == Mode \in {"main", "order"}
Builds(event) == event.what # "other" \/ Mode = "main"
Going == {i \in DOMAIN runs: runs[i].state = "runs"}
InItsGroup(event) ==
    IF event.what = "other" /\ Mode \notin {"main", "skip"} THEN {}
    ELSE {i \in Going: OneGroup \/ runs[i].commit = event.commit}

(* An event's run is in the group of one that is going, which ends. *)
Cancel ==
    /\ UNCHANGED <<head, slow, signed, signs, others, due, built, waits, sweep>>
    /\ \E event \in Due: \E i \in InItsGroup(event): runs' = Read([runs EXCEPT ![i] = Over(@, "cancelled")])

(* A run for another label has another name, so it is none of `runs`, but where it hides them. *)
Start ==
    /\ \E event \in Due:
        LET run(state) == [commit |-> event.commit, signed |-> event.signed, state |-> state, listed |-> FALSE,
                           asked |-> IF OneGroup \/ Mode = "event" THEN "yes" ELSE "no"]
        IN  /\ InItsGroup(event) = {}
            /\ runs' = IF Builds(event) THEN Append(runs, run("runs"))
                       ELSE IF Mode = "hides" THEN Append(runs, run("skipped"))
                       ELSE runs
            /\ due' = [due EXCEPT ![event] = @ - 1]
            /\ built' = IF Builds(event) THEN built + 1 ELSE built
    /\ waits' = ~OneGroup
    /\ UNCHANGED <<head, slow, signed, signs, others, sweep>>

(* What a run does. *)

Ask ==
    /\ \E i \in Going:
        /\ runs[i].asked = "no"
        /\ \/ runs' = [runs EXCEPT ![i].asked = "yes", ![i].signed = signed]
           \/ runs' = [runs EXCEPT ![i].asked = "lost"]
    /\ UNCHANGED <<head, slow, signed, signs, others, due, built, waits, sweep>>

Finish ==
    /\ UNCHANGED <<head, slow, signed, signs, others, due, built, waits, sweep>>
    /\ \E i \in Going:
        /\ runs[i].asked # "no"
        /\ runs' = Read([runs EXCEPT ![i] = Over(@, Outcome(runs[i].commit, runs[i].signed))])

(* What the sweep does. *)

Look ==
    /\ waits /\ ~sweep.goes
    /\ waits' = FALSE
    /\ sweep' = [goes |-> TRUE, newest |-> IF Mode = "first" THEN head ELSE 0]
    /\ runs' = IF Mode = "first" THEN runs ELSE [i \in DOMAIN runs |-> [runs[i] EXCEPT !.listed = i \in Going]]
    /\ UNCHANGED <<head, slow, signed, signs, others, due, built>>

(* A push between its answer and its request changes nothing: what it ends is older still. *)
End ==
    /\ sweep.goes
    /\ sweep' = Idle
    /\ UNCHANGED <<head, slow, signed, signs, others, due, built, waits>>
    /\ LET older(run) == /\ run.state = "runs"
                         /\ IF Mode = "first" THEN run.commit # sweep.newest ELSE run.listed /\ run.commit # head
       IN runs' = Read([i \in DOMAIN runs |->
                          IF older(runs[i]) THEN Over(runs[i], "cancelled") ELSE [runs[i] EXCEPT !.listed = FALSE]])

Next == Push \/ Sign \/ Other \/ Cancel \/ Start \/ Ask \/ Finish \/ Look \/ End

(* A push or a label may come or not. What GitHub was asked for it does in the end. *)
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Cancel) /\ WF_vars(Start) /\ WF_vars(Ask) /\ WF_vars(Finish) /\ WF_vars(Look) /\ WF_vars(End)

(* What is read of the newest commit. *)

Of(commit) == {i \in DOMAIN runs: runs[i].commit = commit}
Newest(set) == CHOOSE i \in set: \A j \in set: j <= i

(* ci(): whether the merger takes the commit's CI for failed. *)
Failed ==
    \E i \in Of(head):
        \/ runs[i].state = "failed"
        \/ runs[i].state = "cancelled" /\ (Mode \in {"main", "counts"} \/ i = Newest(Of(head)))

(* checked(): what the fixer is told of the builds, the newest run of the name. *)
Told == runs[Newest(Of(head))]

(* What must never happen: a commit counts as failed though no build of it failed and none is on its way. *)
OnlyAFailureFails ==
    Failed =>
        \/ \E i \in Of(head): runs[i].state = "failed"
        \/ \E event \in Due: event.commit = head /\ event.what # "other"

(* A label that changes nothing they build starts no builds. *)
NoBuildForNothing == built <= head + signs

(* What a build of the newest commit says is not hidden by a run that built nothing. *)
NothingHidden == Of(head) # {} => Told.state # "skipped"

(* An older commit's run goes on only until the newest one's shows, and the sweep that this asks for is over. *)
OlderEnds ==
    (\E i \in Going: runs[i].commit # head) =>
        waits \/ sweep.goes \/ \E event \in Due: event.commit = head /\ event.what = "push"

(* What the newest run should say. Where no event says that the label went off, what was so with it stands. *)
Right == {Outcome(head, signed)} \cup IF ~signed /\ FALSE \notin Says THEN {Outcome(head, TRUE)} ELSE {}

(* What must happen in the end: the newest build is of the newest commit, with the labels it has, and has ended. *)
Answered ==
    <>[](Of(head) # {} /\ (Told.state \in Right \/ (Told.asked = "lost" /\ Told.state \in {"passed", "failed"})))
=============================================================================
