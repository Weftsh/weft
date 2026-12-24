---------------------------- MODULE WarmCheckout ----------------------------
(***************************************************************************)
(* Runs of tools/warm.sh in one checkout, each to put main's compiled      *)
(* dependencies there as `target` (decision 0253). WarmDependencies.tla    *)
(* has the release they come from; here it is what the runs share: `target`*)
(* and the folder `target.warm` beside it.                                 *)
(*                                                                         *)
(* A run takes the checkout's lock or ends. Then it looks whether there is *)
(* a `target`, clears away what lies beside it, downloads the archive,     *)
(* checks it, unpacks it beside `target`, renames that onto `target`, and  *)
(* clears away what is left. The programs it starts for this (`rm`,        *)
(* `curl`, `tar`, `mv`) hold the lock too, for as long as they run.        *)
(*                                                                         *)
(* A run can be stopped at any step in three ways: with the program it     *)
(* started, without it, which then goes on alone, or by a signal that lets *)
(* it clear away first, also while that program goes on. A program can     *)
(* break off at any step. Meanwhile a build of the session may make a      *)
(* `target` of its own: first the folder, then something in it.            *)
(*                                                                         *)
(* Mode "right" is the rule. The naive versions: "no-lock" has no lock,    *)
(* "own-lock" has one that the programs do not hold, "in-place" unpacks    *)
(* as `target` itself, "asks-first" looks for a `target` before it has the *)
(* lock and not after, and "heeds" clears away at a signal also while it   *)
(* renames. The last two are what warm.sh first did.                       *)
(*                                                                         *)
(* A program goes on writing in `target.warm` though that was removed and  *)
(* made again. `tar` could not, but the rule holds without that help. Left *)
(* out: whoever removes `target`.                                          *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS
    Runs,       \* how many runs there are at most
    Mode

VARIABLES
    run,        \* where each run is
    todo,       \* what the program it started has yet to do: files to write, or the rename
    open,       \* whether that program is in the middle of the first of these
    removes,    \* whether an `rm` it started is at work
    lock,       \* the run that took the lock last, or 0
    beside,     \* what is in `target.warm`
    target,     \* what is in `target` of the dependencies
    own         \* what a build made there: nothing, the folder alone, or something in it

vars == <<run, todo, open, removes, lock, beside, target, own>>

R == 1..Runs
Halves == {"first", "second"}       \* of the dependencies, unpacked
Files == Halves \cup {"archive"}

\* A file is absent, being written by a run's program (or left so by it), or whole.
Absent == 0
Whole == Runs + 1

Ends == {"busy", "done", "stopped"}
Works == {"downloads", "unpacks", "renames"}

TypeOK ==
    /\ run \in [R -> Ends \cup Works \cup {"asks", "locks", "looks", "clears", "leaves", "quits"}]
    /\ \A r \in R : todo[r] \in {<<>>, <<"archive">>, <<"first", "second">>, <<"second">>, <<"target">>}
    /\ open \in [R -> BOOLEAN]
    /\ removes \in [R -> BOOLEAN]
    /\ lock \in 0..Runs
    /\ beside \in [Files -> 0..Whole]
    /\ target \in [Halves -> 0..Whole]
    /\ own \in {"nothing", "folder", "something"}

Init ==
    /\ run = [r \in R |-> IF Mode = "asks-first" THEN "asks" ELSE "locks"]
    /\ todo = [r \in R |-> <<>>]
    /\ open = [r \in R |-> FALSE]
    /\ removes = [r \in R |-> FALSE]
    /\ lock = 0
    /\ beside = [f \in Files |-> Absent]
    /\ target = [h \in Halves |-> Absent]
    /\ own = "nothing"

Clear == \A f \in Files : beside[f] = Absent
None == \A h \in Halves : target[h] = Absent
Put == \A h \in Halves : target[h] = Whole
IsThere == own # "nothing" \/ ~None

Holds(r) == run[r] \notin Ends \/ (Mode # "own-lock" /\ (todo[r] # <<>> \/ removes[r]))
Free == lock = 0 \/ ~Holds(lock)

(* The run itself. *)

AskFirst(r) ==
    /\ run[r] = "asks"
    /\ run' = [run EXCEPT ![r] = IF IsThere THEN "done" ELSE "locks"]
    /\ UNCHANGED <<todo, open, removes, lock, beside, target, own>>

Lock(r) ==
    /\ run[r] = "locks"
    /\ IF Free \/ Mode = "no-lock"
        THEN run' = [run EXCEPT ![r] = "looks"] /\ lock' = r
        ELSE run' = [run EXCEPT ![r] = "busy"] /\ UNCHANGED lock
    /\ UNCHANGED <<todo, open, removes, beside, target, own>>

\* Whether there is a `target` or not, what lies beside it goes: at once, or before the run leaves.
Look(r) ==
    /\ run[r] = "looks"
    /\ run' = [run EXCEPT ![r] = IF IsThere /\ Mode # "asks-first" THEN "leaves" ELSE "clears"]
    /\ removes' = [removes EXCEPT ![r] = TRUE]
    /\ UNCHANGED <<todo, open, lock, beside, target, own>>

\* The program is through, and the run takes the next step.
GoOn(r) ==
    /\ run[r] \in Works
    /\ todo[r] = <<>>
    /\ LET next ==
            CASE run[r] = "downloads" /\ beside["archive"] = Whole -> "unpacks"
              [] run[r] = "unpacks" /\ Mode # "in-place" -> "renames"
              [] OTHER -> "leaves"
       IN
        /\ run' = [run EXCEPT ![r] = next]
        /\ todo' = [todo EXCEPT ![r] =
            CASE next = "unpacks" -> <<"first", "second">> [] next = "renames" -> <<"target">> [] OTHER -> <<>>]
        /\ removes' = [removes EXCEPT ![r] = next = "leaves"]
    /\ UNCHANGED <<open, lock, beside, target, own>>

(* What it started, which goes on by itself when the run alone was stopped. *)

RemoveOne(r) ==
    /\ removes[r]
    /\ \E f \in Files : beside[f] # Absent /\ beside' = [beside EXCEPT ![f] = Absent]
    /\ UNCHANGED <<run, todo, open, removes, lock, target, own>>

\* `rm` is through, or gives up on a folder that another program of the run still writes in.
Removed(r) ==
    /\ removes[r]
    /\ Clear \/ todo[r] # <<>>
    /\ removes' = [removes EXCEPT ![r] = FALSE]
    /\ run' = [run EXCEPT ![r] =
        CASE @ = "clears" -> "downloads" [] @ = "leaves" -> "done" [] @ = "quits" -> "stopped" [] OTHER -> @]
    /\ todo' = [todo EXCEPT ![r] = IF run[r] = "clears" THEN <<"archive">> ELSE @]
    /\ UNCHANGED <<open, lock, beside, target, own>>

InPlace(f) == Mode = "in-place" /\ f \in Halves

\* A file is there from its first byte on, and takes the place of the one with its name.
Begin(r) ==
    /\ todo[r] # <<>> /\ ~open[r]
    /\ LET f == Head(todo[r]) IN
        /\ f \in Files
        /\ IF InPlace(f) THEN target' = [target EXCEPT ![f] = r] /\ UNCHANGED beside
                         ELSE beside' = [beside EXCEPT ![f] = r] /\ UNCHANGED target
    /\ open' = [open EXCEPT ![r] = TRUE]
    /\ UNCHANGED <<run, todo, removes, lock, own>>

\* Whole, unless it was removed or replaced since.
Finish(r) ==
    /\ open[r]
    /\ LET f == Head(todo[r]) IN
        IF InPlace(f) THEN target' = [target EXCEPT ![f] = IF @ = r THEN Whole ELSE @] /\ UNCHANGED beside
                      ELSE beside' = [beside EXCEPT ![f] = IF @ = r THEN Whole ELSE @] /\ UNCHANGED target
    /\ open' = [open EXCEPT ![r] = FALSE]
    /\ todo' = [todo EXCEPT ![r] = Tail(@)]
    /\ UNCHANGED <<run, removes, lock, own>>

\* `mv -T`: in one step, onto nothing or an empty folder, whatever there is to rename by now. Else it changes nothing.
Rename(r) ==
    /\ todo[r] = <<"target">>
    /\ IF own # "something" /\ None /\ \E h \in Halves : beside[h] # Absent
        THEN /\ target' = [h \in Halves |-> beside[h]]
             /\ beside' = [f \in Files |-> IF f \in Halves THEN Absent ELSE beside[f]]
        ELSE UNCHANGED <<target, beside>>
    /\ todo' = [todo EXCEPT ![r] = <<>>]
    /\ UNCHANGED <<run, open, removes, lock, own>>

Step(r) ==
    \/ AskFirst(r) \/ Lock(r) \/ Look(r) \/ GoOn(r)
    \/ RemoveOne(r) \/ Removed(r) \/ Begin(r) \/ Finish(r) \/ Rename(r)

(* What goes wrong. *)

\* The program breaks off and says so, or, as a download can, says that all went well.
BreakOff(r) ==
    /\ todo[r] # <<>>
    /\ todo' = [todo EXCEPT ![r] = <<>>]
    /\ open' = [open EXCEPT ![r] = FALSE]
    /\ \/ run[r] \in Works /\ run' = [run EXCEPT ![r] = "leaves"] /\ removes' = [removes EXCEPT ![r] = TRUE]
       \/ run[r] \notin Works \ {"downloads"} /\ UNCHANGED <<run, removes>>
    /\ UNCHANGED <<lock, beside, target, own>>

StopAll(r) ==
    /\ run[r] \notin Ends
    /\ run' = [run EXCEPT ![r] = "stopped"]
    /\ todo' = [todo EXCEPT ![r] = <<>>]
    /\ open' = [open EXCEPT ![r] = FALSE]
    /\ removes' = [removes EXCEPT ![r] = FALSE]
    /\ UNCHANGED <<lock, beside, target, own>>

StopAlone(r) ==
    /\ run[r] \notin Ends
    /\ run' = [run EXCEPT ![r] = "stopped"]
    /\ UNCHANGED <<todo, open, removes, lock, beside, target, own>>

\* Only a run that has the lock clears away as it goes, and none heeds a signal while it renames: `rm` would take away a
\* part of what `mv` then renames.
Quit(r) ==
    /\ run[r] \notin Ends \cup {"asks", "locks", "quits"}
    /\ run[r] = "renames" => Mode = "heeds"
    /\ run' = [run EXCEPT ![r] = "quits"]
    /\ removes' = [removes EXCEPT ![r] = TRUE]
    /\ UNCHANGED <<todo, open, lock, beside, target, own>>

Stop(r) == StopAll(r) \/ StopAlone(r) \/ Quit(r)

(* A build of the session, which needs a `target` and makes it when there is none. *)
Build ==
    /\ \/ own = "nothing" /\ None /\ own' = "folder"
       \/ own = "folder" /\ own' = "something"
    /\ UNCHANGED <<run, todo, open, removes, lock, beside, target>>

\* Nothing left to happen: a place to rest, not a deadlock.
Rest == (\A r \in R : run[r] \in Ends /\ todo[r] = <<>> /\ ~removes[r]) /\ UNCHANGED vars

Next == (\E r \in R : Step(r) \/ BreakOff(r) \/ Stop(r)) \/ Build \/ Rest

\* A run and what it started go on until they are over. That something goes wrong, or that a build comes, may be or not.
Spec == Init /\ [][Next]_vars /\ (\A r \in R : WF_vars(Step(r)))

-----------------------------------------------------------------------------
(* What must never happen. *)

\* There is a `target` with only a part of the dependencies.
NeverHalf == None \/ Put

\* The archive changes after its check, while it is unpacked.
OnlyCheckedUnpacked == \A r \in R : run[r] = "unpacks" => beside["archive"] = Whole

\* A run downloads or unpacks what another has put in place.
NotTwice == Put => \A r \in R : run[r] \notin {"clears", "downloads", "unpacks"}

\* Something lies beside `target` though the last run that had the lock went through, and nothing of it still runs.
NothingBeside == lock # 0 /\ Free /\ run[lock] = "done" => Clear

\* A run that goes through leaves there what a stopped one left.
ClearedAway == [][\A r \in R : run[r] # "done" /\ run'[r] = "done" => Clear']_vars

\* A `target` with something in it is changed: the dependencies, or what a build made.
LeftAlone == [][Put \/ own = "something" => UNCHANGED target]_vars

(* What must happen in the end. *)

\* Every run ends, and so does all it started.
AllEnd == <>[](\A r \in R : run[r] \in Ends /\ ~Holds(r))
=============================================================================
