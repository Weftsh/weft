-------------------------- MODULE WarmDependencies --------------------------
(***************************************************************************)
(* main's compiled dependencies, kept as files of one GitHub release for   *)
(* cloud sessions to start with (decision 0253). An archive's name says    *)
(* which toolchain and manifests it is for (tools/lib/warm-name.sh), so    *)
(* pushes that change neither share one. Beside each archive lies the      *)
(* bundle of its attestation, named after it, which a session checks it    *)
(* with. Each call to GitHub is a step of its own.                         *)
(*                                                                         *)
(* Every push to main starts a run, and one runs at a time: a run waits    *)
(* for its turn, and takes no other's place. GitHub may let runs begin to  *)
(* wait, and give them their turns, in any order, whichever push came      *)
(* first. A run works with its own push's copy of the workflow and of the  *)
(* script that puts up, however long it waited. In its turn it looks at    *)
(* main as it is now, and ends when main's copy is another than its own,   *)
(* or main's archive has another name: a newer push's run sees to that     *)
(* one. Else it asks whether a whole archive with its name is there, and a *)
(* whole bundle for it. If not, it builds one, looks again, removes what   *)
(* is there under that name, sends its bundle and then its archive, and    *)
(* removes all whole archives but the newest few, and the bundles of all   *)
(* that do not stay. Where it removes both files of a name, the archive    *)
(* goes first. It can be cut off at any step.                              *)
(*                                                                         *)
(* A session looks for the archive with its name, downloads it, then the   *)
(* bundle beside it, and unpacks the archive only if both are whole and    *)
(* the bundle is of that very archive. Either may go at any moment, or     *)
(* another run's may come in its place, and a download may break off: then *)
(* the session builds as it would without them.                            *)
(*                                                                         *)
(* Archives from before there were bundles have none: main begins with     *)
(* some of those, or with nothing.                                         *)
(*                                                                         *)
(* Mode "right" is the rule. The naive versions: "together" lets runs work *)
(* at the same time, "halves" takes broken-off files for files that are    *)
(* there, "unchecked" unpacks whatever came, "asks-early" asks before the  *)
(* run's turn, so that only what follows is one at a time, "archive-first" *)
(* sends the archive before its bundle, "bundle-goes-first" removes the    *)
(* bundle before its archive, "bundle-left" clears away no bundle before   *)
(* it sends its own, "any-state" does not look at main, "replaces" neither *)
(* does, nor keeps the place of a run that waits when one comes, and       *)
(* "any-copy" looks at the name of main's archive, and not at its copy.    *)
(*                                                                         *)
(* Left out: an old run started again by hand, more runs waiting than      *)
(* GitHub keeps (100), and what is inside a file or differs in a copy.     *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    Pushes,     \* how many pushes main gets at most
    Names,      \* how many names they have between them at most
    Copies,     \* how many copies of the workflow they have between them at most
    Keep,       \* how many whole archives stay
    Mode

VARIABLES
    name,       \* the name each push's archive has, numbered as they come up, or 0 before the push
    copy,       \* which copy of the workflow and its script each push has, numbered likewise, or 0 before the push
    run,        \* where each push's run is
    saw,        \* the files each run read that it is to remove
    release,    \* the files there are, the oldest first
    whole,      \* those that are whole
    session,    \* where the session is
    found,      \* the run whose archive it found, or 0
    got         \* whether the archive it downloaded is whole, and then whether its own whole bundle came too

runs == <<name, copy, run, saw, release, whole>>
sessions == <<session, found, got>>
vars == <<runs, sessions>>

Runs == 1..Pushes
Pushed == {r \in Runs : name[r] # 0}
Last == Cardinality(Pushed)

\* A file is called by what it is and the run that sent it. Its name in the release is `Named`.
Archive(r) == [kind |-> "archive", by |-> r]
Bundle(r) == [kind |-> "bundle", by |-> r]
AllFiles == [kind : {"archive", "bundle"}, by : Runs]
Named(f) == <<f.kind, name[f.by]>>
Files == {release[i] : i \in 1..Len(release)}

Over == {"unpushed", "before", "done", "replaced", "refused", "cut"}
Working == {r \in Runs : run[r] \notin Over \cup {"comes", "waits"}}

TypeOK ==
    /\ name \in [Runs -> 0..Names]
    /\ copy \in [Runs -> 0..Copies]
    /\ run \in [Runs -> Over \cup
        {"comes", "waits", "builds", "clears", "sends-first", "between", "sends-second", "lists", "tidies"}]
    /\ saw \in [Runs -> SUBSET AllFiles]
    /\ whole \subseteq Files
    /\ Files \subseteq {f \in AllFiles : f.by \in Pushed}
    /\ Len(release) = Cardinality(Files)
    /\ \A f, g \in Files : Named(f) = Named(g) => f = g
    /\ session \in {"looks", "downloads", "asks", "unpacked", "builds"}
    /\ found \in 0..Pushes
    /\ got \in BOOLEAN

\* The first `old` pushes came before there were bundles, and each left an archive under a name of its own. The next push
\* starts a run.
Init == \E old \in 0..Keep :
    /\ \E n \in 1..(old + 1) :
        name = [r \in Runs |-> IF r <= old THEN r ELSE IF r = old + 1 THEN n ELSE 0]
    /\ copy = [r \in Runs |-> IF r <= old + 1 THEN 1 ELSE 0]
    /\ run = [r \in Runs |-> IF r <= old THEN "before" ELSE IF r = old + 1 THEN "comes" ELSE "unpushed"]
    /\ saw = [r \in Runs |-> {}]
    /\ release = [r \in 1..old |-> Archive(r)]
    /\ whole = {Archive(r) : r \in 1..old}
    /\ session = "looks"
    /\ found = 0
    /\ got = FALSE

(* The runs. *)

\* `r` begins to wait for its turn.
Waiting(r) ==
    [q \in Runs |-> IF q = r THEN "waits" ELSE IF run[q] = "waits" /\ Mode = "replaces" THEN "replaced" ELSE run[q]]

\* A push with a name there was before, or with a new one, and so with its copy.
Push ==
    /\ Last < Pushes
    /\ \E n \in 1..Names :
        /\ \A m \in 1..(n - 1) : \E r \in Pushed : name[r] = m
        /\ name' = [name EXCEPT ![Last + 1] = n]
    /\ \E c \in 1..Copies :
        /\ \A d \in 1..(c - 1) : \E r \in Pushed : copy[r] = d
        /\ copy' = [copy EXCEPT ![Last + 1] = c]
    /\ run' = [run EXCEPT ![Last + 1] = "comes"]
    /\ UNCHANGED <<saw, release, whole, sessions>>

\* Both files of the name are there. It knows them by their names, not by who sent them.
IsThere(n) == \A kind \in {"archive", "bundle"} :
    \E f \in Files : Named(f) = <<kind, n>> /\ (f \in whole \/ Mode = "halves")

\* A run has nothing to do: main has another copy or another name by now, or the files are there. Main is looked at first,
\* and what is there changes only by the run whose turn it is, so the two are one step.
NothingToDo(r) ==
    \/ Mode \notin {"replaces", "any-state", "any-copy"} /\ copy[r] # copy[Last]
    \/ Mode \notin {"replaces", "any-state"} /\ name[r] # name[Last]
    \/ IsThere(name[r])

\* GitHub creates the runs of two pushes in any order: any that comes may be the next to wait.
Come(r) ==
    /\ run[r] = "comes"
    /\ run' = IF Mode = "asks-early" /\ NothingToDo(r) THEN [run EXCEPT ![r] = "done"] ELSE Waiting(r)
    /\ UNCHANGED <<name, copy, saw, release, whole, sessions>>

\* Its turn comes, before or after that of others that wait, and it looks and asks.
Turn(r) ==
    /\ run[r] = "waits"
    /\ Working = {} \/ Mode = "together"
    /\ run' = [run EXCEPT ![r] = IF Mode # "asks-early" /\ NothingToDo(r) THEN "done" ELSE "builds"]
    /\ UNCHANGED <<name, copy, saw, release, whole, sessions>>

\* It has built its archive, and looks again.
LookAgain(r) ==
    /\ run[r] = "builds"
    /\ IF IsThere(name[r])
        THEN run' = [run EXCEPT ![r] = "done"] /\ UNCHANGED saw
        ELSE /\ run' = [run EXCEPT ![r] = "clears"]
             /\ saw' = [saw EXCEPT ![r] =
                    {f \in Files : name[f.by] = name[r] /\ (f.kind = "archive" \/ Mode # "bundle-left")}]
    /\ UNCHANGED <<name, copy, release, whole, sessions>>

GoesFirst == IF Mode = "bundle-goes-first" THEN "bundle" ELSE "archive"

\* It removes one of the files it read, by its id, whatever has become of that one since: all archives, then all bundles.
Remove(r) ==
    /\ run[r] \in {"clears", "tidies"}
    /\ \E f \in saw[r] :
        /\ f.kind = GoesFirst \/ \A g \in saw[r] : g.kind # GoesFirst
        /\ saw' = [saw EXCEPT ![r] = @ \ {f}]
        /\ release' = SelectSeq(release, LAMBDA g : g # f)
        /\ whole' = whole \ {f}
    /\ UNCHANGED <<name, copy, run, sessions>>

First(r) == IF Mode = "archive-first" THEN Archive(r) ELSE Bundle(r)
Second(r) == IF Mode = "archive-first" THEN Bundle(r) ELSE Archive(r)

\* A file is there from its first byte on, and not whole. GitHub refuses a name that is there.
Begin(r, file, next) ==
    /\ IF \E f \in Files : Named(f) = Named(file)
        THEN run' = [run EXCEPT ![r] = "refused"] /\ UNCHANGED release
        ELSE run' = [run EXCEPT ![r] = next] /\ release' = Append(release, file)
    /\ UNCHANGED <<name, copy, saw, whole, sessions>>

End(r, file, next) ==
    /\ IF file \in Files
        THEN run' = [run EXCEPT ![r] = next] /\ whole' = whole \cup {file}
        ELSE run' = [run EXCEPT ![r] = "refused"] /\ UNCHANGED whole
    /\ UNCHANGED <<name, copy, saw, release, sessions>>

Send(r) ==
    \/ run[r] = "clears" /\ saw[r] = {} /\ Begin(r, First(r), "sends-first")
    \/ run[r] = "sends-first" /\ End(r, First(r), "between")
    \/ run[r] = "between" /\ Begin(r, Second(r), "sends-second")
    \/ run[r] = "sends-second" /\ End(r, Second(r), "lists")

Archives == {f \in Files : f.kind = "archive"}

\* The whole archives with at least `Keep` newer whole ones.
OldArchives == {release[i] : i \in {j \in 1..Len(release) :
    /\ release[j] \in Archives \cap whole
    /\ Cardinality({k \in (j + 1)..Len(release) : release[k] \in Archives \cap whole}) >= Keep}}

\* Those, and each bundle, whole or not, with none of the other archives beside it.
Old == OldArchives \cup
    {f \in Files \ Archives : \A a \in Archives \ OldArchives : name[a.by] # name[f.by]}

List(r) ==
    /\ run[r] = "lists"
    /\ run' = [run EXCEPT ![r] = "tidies"]
    /\ saw' = [saw EXCEPT ![r] = Old]
    /\ UNCHANGED <<name, copy, release, whole, sessions>>

Finish(r) ==
    /\ run[r] = "tidies"
    /\ saw[r] = {}
    /\ run' = [run EXCEPT ![r] = "done"]
    /\ UNCHANGED <<name, copy, saw, release, whole, sessions>>

CutOff(r) ==
    /\ run[r] \notin Over
    /\ run' = [run EXCEPT ![r] = "cut"]
    /\ saw' = [saw EXCEPT ![r] = {}]
    /\ UNCHANGED <<name, copy, release, whole, sessions>>

Step(r) ==
    \/ Come(r) \/ Turn(r) \/ LookAgain(r) \/ Remove(r)
    \/ Send(r) \/ List(r) \/ Finish(r)

(* The session, which is at any commit main had. *)

Look ==
    /\ session = "looks"
    /\ \E r \in Pushed :
        LET named == {f \in Files : Named(f) = <<"archive", name[r]>>} IN
        IF named = {} THEN session' = "builds" /\ UNCHANGED found
                      ELSE session' = "downloads" /\ found' \in {f.by : f \in named}
    /\ UNCHANGED <<runs, got>>

\* It downloads the archive it found, all of it or a part.
Download ==
    /\ session = "downloads"
    /\ IF Archive(found) \in Files
        THEN session' = "asks" /\ got' \in {FALSE, Archive(found) \in whole} /\ UNCHANGED found
        ELSE session' = "builds" /\ found' = 0 /\ UNCHANGED got
    /\ UNCHANGED runs

\* It downloads the bundle that lies beside that name by now, holds the archive to it, and unpacks the archive or not.
Check ==
    /\ session = "asks"
    /\ LET beside == {f \in Files : Named(f) = <<"bundle", name[found]>>} IN
        /\ got' \in {FALSE, got /\ Bundle(found) \in beside \cap whole}
        /\ session' = IF got' \/ Mode = "unchecked" THEN "unpacked" ELSE "builds"
    /\ found' = 0
    /\ UNCHANGED runs

SessionStep == Look \/ Download \/ Check

\* Nothing left to happen: a place to rest, not a deadlock.
Rest == (\A r \in Runs : run[r] \in Over) /\ session \in {"unpacked", "builds"} /\ UNCHANGED vars

Next == Push \/ (\E r \in Runs : Step(r) \/ CutOff(r)) \/ SessionStep \/ Rest

\* A run goes on until it is over or cut off, and so does the session. A push may come or not.
Spec == Init /\ [][Next]_vars /\ (\A r \in Runs : WF_vars(Step(r))) /\ WF_vars(SessionStep)

-----------------------------------------------------------------------------
(* What must never happen. *)

\* A session unpacks an archive that is not whole, or that it has not held to its own whole bundle.
OnlyWholeUnpacked == session = "unpacked" => got

\* An archive that a run sent is there, whole or not, without its whole bundle, wherever a run was cut off: whoever finds
\* one can check it. Only those from before there were bundles have none.
NeverWithoutBundle == \A r \in Runs : run[r] # "before" /\ Archive(r) \in Files => Bundle(r) \in whole

\* A run removes a file that another is still sending.
SendsUndisturbed == \A r \in Runs :
    /\ run[r] = "sends-first" => First(r) \in Files
    /\ run[r] = "sends-second" => Second(r) \in Files

\* A run removes one of the files it has just put up.
KeepsItsOwn == \A r \in Runs : run[r] \in {"lists", "tidies"} => {Archive(r), Bundle(r)} \subseteq whole

\* A run is done with tidying, and a bundle is left with no archive beside it.
NoBundleLeft == \A r \in Runs :
    run[r] = "tidies" /\ saw[r] = {} => \A f \in Files : f.kind = "bundle" => Archive(f.by) \in Files

\* A whole archive with its bundle is replaced by another under the same name: one goes only as old, after one with
\* another name came. Only one without its bundle is replaced.
NeverReplaced ==
    [][\A f \in whole \ whole' : f.kind = "archive" /\ Bundle(f.by) \in whole =>
        \E r \in Runs : run[r] = "tidies" /\ f \in saw[r] /\ name[r] # name[f.by]]_vars

\* A run starts to build with a copy of the workflow that is not main's in its turn: a build that fails for what the copy
\* says would be tried again by each run that waits, before the run of the push that mended it.
BuildsWithMainsCopy ==
    [][\A r \in Runs : run[r] # "builds" /\ run'[r] = "builds" => copy[r] = copy[Last]]_vars

Newest == run[Last] = "cut" \/ \E r \in Runs : name[r] = name[Last] /\ {Archive(r), Bundle(r)} \subseteq whole

\* No run is going or waiting, the last one was not cut off, and no whole archive with its bundle is there for main's newest
\* state. `NewestIsThere` says so of the end, and takes far longer to check.
NewestAtRest == (\A r \in Runs : run[r] \in Over) => Newest

(* What must happen in the end. *)

\* Once main rests, and unless its last run is cut off, a whole archive for its newest state is there with its bundle, and
\* both stay.
NewestIsThere == <>[]Newest

\* The session gets on with its work, with the archive or without.
SessionGoesOn == <>(session \in {"unpacked", "builds"})
=============================================================================
