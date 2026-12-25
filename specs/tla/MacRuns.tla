------------------------------ MODULE MacRuns ------------------------------
(***************************************************************************)
(* The runs of mac.yml on main (issues 1009 and 1011): each push asks for  *)
(* one, GitHub often has no Mac for it, and then the run asks for another, *)
(* while others push.                                                      *)
(*                                                                         *)
(* Runs are in what GitHub calls a concurrency group: one is going and one *)
(* waits, and a newer one takes the place of the one that waits. A run     *)
(* here waits a moment also when none is going.                            *)
(*                                                                         *)
(* A Mac takes the run that is going, which ends green or red, or none     *)
(* does. Its last job then does what is left, and the run is going until   *)
(* that has ended. Red: it tells of the fault. No Mac: it looks whether a  *)
(* newer run exists, which checks these changes too. If none does, it      *)
(* starts a run of main's newest commit, with a count one higher than its  *)
(* own; at the last count it says in an issue that no Mac came. Pushes may *)
(* land between the look and what follows it.                              *)
(*                                                                         *)
(* Pushes go on for ever, or stop for good at any moment. Of a run's       *)
(* commit only this matters: is it main's newest? The next push ends that, *)
(* and nothing brings it back. So any number of pushes is a few states.    *)
(*                                                                         *)
(* Variant "safe" is the above. The broken ones each change one thing:     *)
(* "old" starts a run of its own commit again, as GitHub's "run again"     *)
(* does; "forgets" starts one without the count, which begins at 1;        *)
(* "cancels" has a push end the run that is going. "blind" does not look   *)
(* for a newer run, and breaks nothing that is claimed here.               *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Tries,      \* how many runs in a row are asked for, a push's own the first
    Variant     \* "safe", or one of the others above

VARIABLES
    stopped,    \* nobody pushes any more
    going,      \* the run that is going, or None
    step,       \* where it is: "runs", "red", "noMac", "asks" for another, "tells" that no Mac came; or "none"
    waits,      \* the run that waits, or None
    newest,     \* what is known of main's newest commit: "nothing", a "mac" ended a run of it, or an "issue" says none came
    row,        \* how many runs in a row ended and no Mac took them, counted up to Tries
    cut,        \* a push ended a run that was going
    untold,     \* a run that a Mac took failed, and it ended without a word
    backwards   \* a run of an older commit took the place of one of the newest

vars == <<stopped, going, step, waits, newest, row, cut, untold, backwards>>

\* A run: whether its commit is main's newest, and its count.
None == [newest |-> FALSE, count |-> 0]
Runs == [newest : BOOLEAN, count : 1..(Tries + 1)]

TypeOK ==
    /\ stopped \in BOOLEAN
    /\ going \in Runs \cup {None} /\ waits \in Runs \cup {None}
    /\ step \in {"none", "runs", "red", "noMac", "asks", "tells"} /\ (step = "none" <=> going = None)
    /\ newest \in {"nothing", "mac", "issue"} /\ row \in 0..Tries
    /\ cut \in BOOLEAN /\ untold \in BOOLEAN /\ backwards \in BOOLEAN

\* A Mac checked all there is before the first push.
Init ==
    /\ stopped = FALSE /\ going = None /\ step = "none" /\ waits = None
    /\ newest = "mac" /\ row = 0
    /\ cut = FALSE /\ untold = FALSE /\ backwards = FALSE

\* The run that was going has ended.
Leaves == going' = None /\ step' = "none"

Push ==
    /\ ~stopped
    /\ waits' = [newest |-> TRUE, count |-> 1]
    /\ newest' = "nothing"
    /\ IF Variant = "cancels" /\ going # None
       THEN Leaves /\ cut' = TRUE /\ untold' = (untold \/ step = "red")
       ELSE /\ going' = [going EXCEPT !.newest = FALSE]
            /\ UNCHANGED <<step, cut, untold>>
    /\ UNCHANGED <<stopped, row, backwards>>

Stop ==
    /\ ~stopped /\ stopped' = TRUE
    /\ UNCHANGED <<going, step, waits, newest, row, cut, untold, backwards>>

Start ==
    /\ going = None /\ waits # None
    /\ going' = waits /\ step' = "runs" /\ waits' = None
    /\ UNCHANGED <<stopped, newest, row, cut, untold, backwards>>

\* A Mac took the run. A green one has nothing left to do.
MacEnds ==
    /\ step = "runs"
    /\ \/ Leaves
       \/ step' = "red" /\ UNCHANGED going
    /\ newest' = IF going.newest THEN "mac" ELSE newest
    /\ row' = 0
    /\ UNCHANGED <<stopped, waits, cut, untold, backwards>>

TellsRed ==
    /\ step = "red" /\ Leaves
    /\ UNCHANGED <<stopped, waits, newest, row, cut, untold, backwards>>

NoMacCame ==
    /\ step = "runs" /\ step' = "noMac"
    /\ row' = IF row < Tries THEN row + 1 ELSE row
    /\ UNCHANGED <<stopped, going, waits, newest, cut, untold, backwards>>

\* While this run is going, a newer one can only be the one that waits.
Looks ==
    /\ step = "noMac"
    /\ IF waits # None /\ Variant # "blind"
       THEN Leaves
       ELSE step' = (IF going.count < Tries THEN "asks" ELSE "tells") /\ UNCHANGED going
    /\ UNCHANGED <<stopped, waits, newest, row, cut, untold, backwards>>

\* What it starts takes the place of the run of a push that came since the look.
Asks ==
    /\ step = "asks" /\ Leaves
    /\ waits' = [newest |-> Variant = "old" => going.newest,
                 count |-> IF Variant = "forgets" THEN 1 ELSE going.count + 1]
    /\ backwards' = (backwards \/ (waits.newest /\ ~waits'.newest))
    /\ UNCHANGED <<stopped, newest, row, cut, untold>>

\* The issue names the commit of this run, which a push may have made an older one.
TellsNoMac ==
    /\ step = "tells" /\ Leaves
    /\ newest' = IF going.newest THEN "issue" ELSE newest
    /\ UNCHANGED <<stopped, waits, row, cut, untold, backwards>>

\* Every run ends in time, by a Mac or because none came, and its last job too.
Ends == MacEnds \/ NoMacCame
LastJob == TellsRed \/ Looks \/ Asks \/ TellsNoMac

Next == Push \/ Stop \/ Start \/ Ends \/ LastJob

\* Whether anyone pushes, or stops, is open, and so is whether a Mac ever comes.
Spec == Init /\ [][Next]_vars /\ WF_vars(Start) /\ WF_vars(Ends) /\ WF_vars(LastJob)

(***************************************************************************)
(* What must never happen.                                                 *)
(***************************************************************************)

\* No push ends a run that is going.
StartedRunEnds == ~cut

\* What is asked for never checks older code than the run whose place it takes.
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
