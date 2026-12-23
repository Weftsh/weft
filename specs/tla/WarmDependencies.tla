-------------------------- MODULE WarmDependencies --------------------------
(***************************************************************************)
(* main's compiled dependencies, kept as files of one GitHub release for   *)
(* cloud sessions to start with (decision 0253). A file's name says which  *)
(* toolchain and manifests it is for (tools/lib/warm-name.sh), so pushes   *)
(* that change neither share one. Each call to GitHub is a step of its     *)
(* own.                                                                    *)
(*                                                                         *)
(* Every push to main starts a run, and one runs at a time: a run waits    *)
(* for its turn, and a newer one takes the place of one that still waits.  *)
(* In its turn it asks whether a whole file with its name is there. If     *)
(* not, it builds one, looks again, removes what a run that was cut off    *)
(* while sending left under that name, sends its file, and removes all     *)
(* whole files but the newest few. It can be cut off at any step.          *)
(*                                                                         *)
(* A session looks for the file with its name, downloads it, and unpacks   *)
(* it only if it is whole. What is attested is a whole file, so one check  *)
(* stands for both here. The file may go at any moment, and the download   *)
(* may break off: then the session builds as it would without it.          *)
(*                                                                         *)
(* Mode "right" is the rule. The naive versions: "together" lets runs work *)
(* at the same time, "halves" takes a broken-off file for one that is      *)
(* there, "unchecked" unpacks whatever came, and "asks-early" asks before  *)
(* the run's turn, so that only what follows is one at a time.             *)
(*                                                                         *)
(* Taken as given, though GitHub does not promise it: runs begin to wait   *)
(* in the order of their pushes. Left out: an old run started again by     *)
(* hand, and what is inside a file.                                        *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    Pushes,     \* how many pushes main gets at most
    Names,      \* how many names they have between them at most
    Keep,       \* how many whole files stay
    Mode

VARIABLES
    name,       \* the name each push's file has, numbered as they come up, or 0 before the push
    run,        \* where each push's run is
    saw,        \* the files each run read that it is to remove
    release,    \* the files there are, the oldest first, each called by the run that sent it
    whole,      \* those that are whole
    session,    \* where the session is
    found,      \* the file it found, or 0
    got         \* whether what it downloaded is whole

runs == <<name, run, saw, release, whole>>
sessions == <<session, found, got>>
vars == <<runs, sessions>>

Runs == 1..Pushes
Pushed == {r \in Runs : name[r] # 0}
Last == Cardinality(Pushed)
Files == {release[i] : i \in 1..Len(release)}
Over == {"unpushed", "done", "replaced", "refused", "cut"}
Working == {r \in Runs : run[r] \notin Over \cup {"early", "waits"}}

TypeOK ==
    /\ name \in [Runs -> 0..Names]
    /\ run \in [Runs -> Over \cup {"early", "waits", "builds", "clears", "sends", "lists", "tidies"}]
    /\ saw \in [Runs -> SUBSET Runs]
    /\ whole \subseteq Files
    /\ Files \subseteq Pushed
    /\ Len(release) = Cardinality(Files)
    /\ session \in {"looks", "downloads", "unpacked", "builds"}
    /\ found \in 0..Pushes
    /\ got \in BOOLEAN

Begins == IF Mode = "asks-early" THEN "early" ELSE "waits"

Init ==
    /\ name = [r \in Runs |-> IF r = 1 THEN 1 ELSE 0]
    /\ run = [r \in Runs |-> IF r = 1 THEN Begins ELSE "unpushed"]
    /\ saw = [r \in Runs |-> {}]
    /\ release = <<>>
    /\ whole = {}
    /\ session = "looks"
    /\ found = 0
    /\ got = FALSE

(* The runs. *)

\* `r` begins to wait for its turn, in the place of whichever waited.
Waiting(r) ==
    [q \in Runs |-> IF q = r THEN "waits" ELSE IF run[q] = "waits" /\ Mode # "together" THEN "replaced" ELSE run[q]]

\* A push with a name there was before, or with a new one.
Push ==
    /\ Last < Pushes
    /\ \E n \in 1..Names :
        /\ \A m \in 1..(n - 1) : \E r \in Pushed : name[r] = m
        /\ name' = [name EXCEPT ![Last + 1] = n]
    /\ run' = IF Mode = "asks-early" THEN [run EXCEPT ![Last + 1] = "early"] ELSE Waiting(Last + 1)
    /\ UNCHANGED <<saw, release, whole, sessions>>

IsThere(n) == \E f \in Files : name[f] = n /\ (f \in whole \/ Mode = "halves")

AskEarly(r) ==
    /\ run[r] = "early"
    /\ run' = IF IsThere(name[r]) THEN [run EXCEPT ![r] = "done"] ELSE Waiting(r)
    /\ UNCHANGED <<name, saw, release, whole, sessions>>

\* Its turn comes, and it asks.
Turn(r) ==
    /\ run[r] = "waits"
    /\ Working = {} \/ Mode = "together"
    /\ run' = [run EXCEPT ![r] = IF Mode # "asks-early" /\ IsThere(name[r]) THEN "done" ELSE "builds"]
    /\ UNCHANGED <<name, saw, release, whole, sessions>>

\* It has built its file, and looks again.
LookAgain(r) ==
    /\ run[r] = "builds"
    /\ IF IsThere(name[r])
        THEN run' = [run EXCEPT ![r] = "done"] /\ UNCHANGED saw
        ELSE /\ run' = [run EXCEPT ![r] = "clears"]
             /\ saw' = [saw EXCEPT ![r] = {f \in Files : name[f] = name[r]}]
    /\ UNCHANGED <<name, release, whole, sessions>>

\* It removes one of the files it read, by its id, whatever has become of that one since.
Remove(r) ==
    /\ run[r] \in {"clears", "tidies"}
    /\ \E f \in saw[r] :
        /\ saw' = [saw EXCEPT ![r] = @ \ {f}]
        /\ release' = SelectSeq(release, LAMBDA g : g # f)
        /\ whole' = whole \ {f}
    /\ UNCHANGED <<name, run, sessions>>

\* The file is there from its first byte on, and not whole. GitHub refuses a name that is there.
Send(r) ==
    /\ run[r] = "clears"
    /\ saw[r] = {}
    /\ IF \E f \in Files : name[f] = name[r]
        THEN run' = [run EXCEPT ![r] = "refused"] /\ UNCHANGED release
        ELSE run' = [run EXCEPT ![r] = "sends"] /\ release' = Append(release, r)
    /\ UNCHANGED <<name, saw, whole, sessions>>

Sent(r) ==
    /\ run[r] = "sends"
    /\ IF r \in Files
        THEN run' = [run EXCEPT ![r] = "lists"] /\ whole' = whole \cup {r}
        ELSE run' = [run EXCEPT ![r] = "refused"] /\ UNCHANGED whole
    /\ UNCHANGED <<name, saw, release, sessions>>

\* The whole files with at least `Keep` newer whole ones.
Old == {release[i] : i \in {j \in 1..Len(release) :
    /\ release[j] \in whole
    /\ Cardinality({k \in (j + 1)..Len(release) : release[k] \in whole}) >= Keep}}

List(r) ==
    /\ run[r] = "lists"
    /\ run' = [run EXCEPT ![r] = "tidies"]
    /\ saw' = [saw EXCEPT ![r] = Old]
    /\ UNCHANGED <<name, release, whole, sessions>>

Finish(r) ==
    /\ run[r] = "tidies"
    /\ saw[r] = {}
    /\ run' = [run EXCEPT ![r] = "done"]
    /\ UNCHANGED <<name, saw, release, whole, sessions>>

CutOff(r) ==
    /\ run[r] \notin Over
    /\ run' = [run EXCEPT ![r] = "cut"]
    /\ saw' = [saw EXCEPT ![r] = {}]
    /\ UNCHANGED <<name, release, whole, sessions>>

Step(r) ==
    \/ AskEarly(r) \/ Turn(r) \/ LookAgain(r) \/ Remove(r)
    \/ Send(r) \/ Sent(r) \/ List(r) \/ Finish(r)

(* The session, which is at any commit main had. *)

Look ==
    /\ session = "looks"
    /\ \E r \in Pushed :
        LET named == {f \in Files : name[f] = name[r]} IN
        IF named = {} THEN session' = "builds" /\ UNCHANGED found
                      ELSE session' = "downloads" /\ found' \in named
    /\ UNCHANGED <<runs, got>>

\* It downloads what it found, looks at what came, and unpacks it or not.
Download ==
    /\ session = "downloads"
    /\ IF found \in Files THEN got' \in {FALSE, (found \in whole)} ELSE UNCHANGED got
    /\ session' = IF got' \/ (found \in Files /\ Mode = "unchecked") THEN "unpacked" ELSE "builds"
    /\ found' = 0
    /\ UNCHANGED runs

SessionStep == Look \/ Download

\* Nothing left to happen: a place to rest, not a deadlock.
Rest == (\A r \in Runs : run[r] \in Over) /\ session \in {"unpacked", "builds"} /\ UNCHANGED vars

Next == Push \/ (\E r \in Runs : Step(r) \/ CutOff(r)) \/ SessionStep \/ Rest

\* A run goes on until it is over or cut off, and so does the session. A push may come or not.
Spec == Init /\ [][Next]_vars /\ (\A r \in Runs : WF_vars(Step(r))) /\ WF_vars(SessionStep)

-----------------------------------------------------------------------------
(* What must never happen. *)

\* A session unpacks a file that is not whole.
OnlyWholeUnpacked == session = "unpacked" => got

\* A run removes a file that another is still sending.
SendsUndisturbed == \A r \in Runs : run[r] = "sends" => r \in Files

\* A run removes the file it has just put up.
KeepsItsOwn == \A r \in Runs : run[r] \in {"lists", "tidies"} => r \in whole

\* A whole file is replaced by another under the same name: one goes only as old, after a file with another name came.
NeverReplaced ==
    [][\A f \in whole \ whole' : \E r \in Runs : run[r] = "tidies" /\ f \in saw[r] /\ name[r] # name[f]]_vars

(* What must happen in the end. *)

\* Once main rests, and unless its last run is cut off, a whole file for its newest state is there and stays.
NewestIsThere == <>[](run[Last] = "cut" \/ \E f \in whole : name[f] = name[Last])

\* The session gets on with its work, with the file or without.
SessionGoesOn == <>(session \in {"unpacked", "builds"})
=============================================================================
