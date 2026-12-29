------------------------------ MODULE MacRuns ------------------------------
(***************************************************************************)
(* The runs of mac.yml on main (issues 1009, 1011 and 2199): each push     *)
(* asks for one, GitHub often has no Mac for it, and then the run asks for *)
(* another, while others push.                                             *)
(*                                                                         *)
(* A push's run comes some time after the push, and the runs of several    *)
(* pushes come in any order. Runs are in what GitHub calls a concurrency   *)
(* group: one is going and one waits, and one that comes takes the place   *)
(* of the one that waits. A run here waits a moment also when none is      *)
(* going.                                                                  *)
(*                                                                         *)
(* A run checks main as it is when it starts, not the commit of its push.  *)
(* A Mac takes it, and it ends green or red, or none does. Its last job    *)
(* then does what is left, and the run is going until that has ended.      *)
(* Red: it tells of the fault. No Mac: it looks whether another run is     *)
(* not over, which will check main as it is later. If there is none, it    *)
(* starts a run with a count one higher than its own; at the last count it *)
(* says in an issue that no Mac came. Runs may come, and pushes land,      *)
(* between the look and what follows it.                                   *)
(*                                                                         *)
(* Pushes go on for ever, or stop for good at any moment. Of a commit only *)
(* this matters: is it main's newest? The next push ends that, and nothing *)
(* brings it back. So any number of pushes is a few states.                *)
(*                                                                         *)
(* Variant "safe" is the above. The broken ones each change one thing:     *)
(* "own" has a run check the commit it was made of, as mac.yml did until   *)
(* issue 2199; "old" starts a run of its own commit again, and that one    *)
(* checks no other; "forgets" starts one without the count, which begins   *)
(* at 1; "cancels" has a run that comes end the one that is going. "blind" *)
(* does not look for another run, and breaks nothing that is claimed here. *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Tries,      \* how many runs in a row are asked for, a push's own the first
    Late,       \* how many pushes at most have a run that has not come yet
    Variant     \* "safe", or one of the others above

VARIABLES
    stopped,    \* nobody pushes any more
    coming,     \* the run of main's newest push has not come yet
    older,      \* how many runs of older pushes have not come yet
    going,      \* the run that is going, or None
    step,       \* where it is: "runs", "red", "noMac", "asks" for another, "tells" that no Mac came; or "none"
    waits,      \* the run that waits, or None
    newest,     \* what is known of main's newest commit: "nothing", a "mac" ended a run of it, or an "issue" says none came
    row,        \* how many runs in a row ended and no Mac took them, counted up to Tries
    cut,        \* a push ended a run that was going
    untold,     \* a run that a Mac took failed, and it ended without a word
    backwards   \* a run that checks older code took the place of one that would check the newest

vars == <<stopped, coming, older, going, step, waits, newest, row, cut, untold, backwards>>

\* A run: whether its commit is main's newest, and its count. Once it is going, its commit is the one it checks.
None == [newest |-> FALSE, count |-> 0]
Runs == [newest : BOOLEAN, count : 1..(Tries + 1)]

\* Whether a run that starts now checks main's newest commit.
ChecksNewest(run) == Variant = "own" \/ (Variant = "old" /\ run.count > 1) => run.newest

TypeOK ==
    /\ stopped \in BOOLEAN /\ coming \in BOOLEAN /\ older \in 0..Late
    /\ going \in Runs \cup {None} /\ waits \in Runs \cup {None}
    /\ step \in {"none", "runs", "red", "noMac", "asks", "tells"} /\ (step = "none" <=> going = None)
    /\ newest \in {"nothing", "mac", "issue"} /\ row \in 0..Tries
    /\ cut \in BOOLEAN /\ untold \in BOOLEAN /\ backwards \in BOOLEAN

\* A Mac checked all there is before the first push.
Init ==
    /\ stopped = FALSE /\ coming = FALSE /\ older = 0 /\ going = None /\ step = "none" /\ waits = None
    /\ newest = "mac" /\ row = 0
    /\ cut = FALSE /\ untold = FALSE /\ backwards = FALSE

\* The run that was going has ended.
Leaves == going' = None /\ step' = "none"

Push ==
    /\ ~stopped
    /\ (IF coming THEN older + 1 ELSE older) < Late
    /\ coming' = TRUE /\ older' = IF coming THEN older + 1 ELSE older
    /\ newest' = "nothing"
    /\ going' = [going EXCEPT !.newest = FALSE]
    /\ waits' = [waits EXCEPT !.newest = FALSE]
    /\ UNCHANGED <<stopped, step, row, cut, untold, backwards>>

\* It takes the place of the run that waits.
Queues(run) ==
    /\ waits' = run
    /\ backwards' = (backwards \/ (waits # None /\ ChecksNewest(waits) /\ ~ChecksNewest(run)))

\* A push's run comes, whichever push it is of.
Comes ==
    /\ \/ coming /\ coming' = FALSE /\ UNCHANGED older /\ Queues([newest |-> TRUE, count |-> 1])
       \/ older > 0 /\ older' = older - 1 /\ UNCHANGED coming /\ Queues([newest |-> FALSE, count |-> 1])
    /\ IF Variant = "cancels" /\ going # None
       THEN Leaves /\ cut' = TRUE /\ untold' = (untold \/ step = "red")
       ELSE UNCHANGED <<going, step, cut, untold>>
    /\ UNCHANGED <<stopped, newest, row>>

Stop ==
    /\ ~stopped /\ stopped' = TRUE
    /\ UNCHANGED <<coming, older, going, step, waits, newest, row, cut, untold, backwards>>

Start ==
    /\ going = None /\ waits # None
    /\ going' = [waits EXCEPT !.newest = ChecksNewest(waits)] /\ step' = "runs" /\ waits' = None
    /\ UNCHANGED <<stopped, coming, older, newest, row, cut, untold, backwards>>

\* A Mac took the run. A green one has nothing left to do.
MacEnds ==
    /\ step = "runs"
    /\ \/ Leaves
       \/ step' = "red" /\ UNCHANGED going
    /\ newest' = IF going.newest THEN "mac" ELSE newest
    /\ row' = 0
    /\ UNCHANGED <<stopped, coming, older, waits, cut, untold, backwards>>

TellsRed ==
    /\ step = "red" /\ Leaves
    /\ UNCHANGED <<stopped, coming, older, waits, newest, row, cut, untold, backwards>>

NoMacCame ==
    /\ step = "runs" /\ step' = "noMac"
    /\ row' = IF row < Tries THEN row + 1 ELSE row
    /\ UNCHANGED <<stopped, coming, older, going, waits, newest, cut, untold, backwards>>

\* While this run is going, another that is not over can only be the one that waits.
Looks ==
    /\ step = "noMac"
    /\ IF waits # None /\ Variant # "blind"
       THEN Leaves
       ELSE step' = (IF going.count < Tries THEN "asks" ELSE "tells") /\ UNCHANGED going
    /\ UNCHANGED <<stopped, coming, older, waits, newest, row, cut, untold, backwards>>

\* What it starts takes the place of a run that came since the look.
Asks ==
    /\ step = "asks" /\ Leaves
    /\ Queues([newest |-> Variant = "old" => going.newest,
               count |-> IF Variant = "forgets" THEN 1 ELSE going.count + 1])
    /\ UNCHANGED <<stopped, coming, older, newest, row, cut, untold>>

\* The issue is about main as it was when this run started, which a push may have made an older one.
TellsNoMac ==
    /\ step = "tells" /\ Leaves
    /\ newest' = IF going.newest THEN "issue" ELSE newest
    /\ UNCHANGED <<stopped, coming, older, waits, row, cut, untold, backwards>>

\* Every run ends in time, by a Mac or because none came, and its last job too.
Ends == MacEnds \/ NoMacCame
LastJob == TellsRed \/ Looks \/ Asks \/ TellsNoMac

Next == Push \/ Comes \/ Stop \/ Start \/ Ends \/ LastJob

\* Whether anyone pushes, or stops, is open, and so is whether a Mac ever comes. The run of every push comes.
Spec == Init /\ [][Next]_vars /\ WF_vars(Comes) /\ WF_vars(Start) /\ WF_vars(Ends) /\ WF_vars(LastJob)

(***************************************************************************)
(* What must never happen.                                                 *)
(***************************************************************************)

\* No run that comes ends the one that is going.
StartedRunEnds == ~cut

\* No run checks older code than the one whose place it takes would have.
NeverOlder == ~backwards

\* No more runs in a row are asked for than Tries.
CountHolds == going.count <= Tries /\ waits.count <= Tries

\* The issue is written only after that many runs in a row that no Mac took.
ToldOnlyThen == step = "tells" => row = Tries

\* Every run that a Mac took and that failed is told before it ends.
RedIsTold == ~untold

(***************************************************************************)
(* What must happen in the end.                                            *)
(***************************************************************************)

\* When pushes stop, a Mac ended a run of the newest commit, or an issue says that none came.
NewestIsAnswered == <>[](stopped => newest # "nothing")

\* Runs come to their end, by a Mac or because none came, also while pushes never stop.
RunsEnd == []<>(waits # None) => []<><<Ends>>_vars
=============================================================================
