------------------------------ MODULE Deploys ------------------------------
(***************************************************************************)
(* Production deploys of one project, from the deploy to production       *)
(* (decision 0040; crates/application/src/deployments.rs, `finish`). Each  *)
(* deploy of the production branch is a revision, numbered in the order   *)
(* the store keeps them (higher is newer). Builds finish in any order,     *)
(* ready, failed, or skipped by the project's own rules (decision 0068).  *)
(* The control plane that hears a build finish ready                       *)
(* reads the alias and decides whether it goes live, then applies that     *)
(* with a compare-and-set on the alias's version, reading again on a       *)
(* conflict. A person rolls back (to the revision production served        *)
(* before) or promotes any ready revision, with the same compare-and-set.  *)
(*                                                                         *)
(* A finished build goes live on its own only if it is newer than the one *)
(* production serves, and not while production is rolled back: a rollback  *)
(* holds until a person promotes something, as Vercel's does.              *)
(*                                                                         *)
(* The control plane may stop, or its store fail, once the build is kept   *)
(* ready and before production has moved. The server's report was not      *)
(* answered then, and comes again; the job queue still holds the deployment *)
(* as untold (JobQueue::told), so the promotion is made then. A report     *)
(* repeated once it was told, its answer lost, moves nothing.              *)
(*                                                                         *)
(* Variants: "naive" promotes every ready build as it finishes (the code   *)
(* before decision 0040); "nopin" checks newer but lets a build override a *)
(* rollback; "stale" checks newer against what production was when the    *)
(* build finished, not against the alias the compare-and-set read. "once"  *)
(* takes a repeated report as done whatever became of the first (the code  *)
(* before 21 December 2026); "again" promotes on every repeated report.    *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS
    MaxDeploys,   \* production deploys in a behaviour
    MaxActs,      \* rollbacks and promotes a person makes, at most
    Keep,         \* earlier revisions the alias keeps for rollback
    MaxLost,      \* promotions lost to a control plane that stopped, at most
    MaxRepeats,   \* reports repeated, at most
    Variant       \* "safe", "naive", "nopin", "stale", "once" or "again"

VARIABLES
    deployed,     \* deploys made so far: revisions 1..deployed
    status,       \* status[r]: "none", "building", "ready", "failed" or "skipped"
    current,      \* the revision production serves, or 0
    previous,     \* earlier revisions, oldest first, at most Keep of them
    pinned,       \* production was rolled back, and nothing has been promoted since
    version,      \* bumped by every change to the alias
    auto,         \* auto[r]: build r's promotion: "idle", "due", "read" or "applied", the queue still to be told
    autoRead,     \* autoRead[r]: the alias build r's promotion read: [version, current, pinned]
    seen,         \* seen[r]: production when build r finished ("stale" decides on this)
    person,       \* what a person read and means to do: [op, target, version]
    acts,         \* rollbacks and promotes a person has started
    wentBack,     \* an automatic promotion moved production to an older revision
    overrode,     \* an automatic promotion moved production while it was rolled back
    untold,       \* builds finished ready whose promotion has not been carried out, as the job queue holds it
    lost,         \* promotions lost so far
    repeats,      \* reports repeated so far
    replayed      \* a repeated report moved production, once the first had been carried out

vars == <<deployed, status, current, previous, pinned, version, auto, autoRead, seen, person, acts,
          wentBack, overrode, untold, lost, repeats, replayed>>
report == <<untold, lost, repeats, replayed>>

Revs == 1..MaxDeploys
NoRead == [version |-> 0, current |-> 0, pinned |-> FALSE]
NoAct == [op |-> "none", target |-> 0, version |-> 0]
Last(s) == s[Len(s)]
Trim(s) == IF Len(s) > Keep THEN SubSeq(s, Len(s) - Keep + 1, Len(s)) ELSE s
Ready(r) == r \in Revs /\ status[r] = "ready"

TypeOK ==
    /\ deployed \in 0..MaxDeploys
    /\ status \in [Revs -> {"none", "building", "ready", "failed", "skipped"}]
    /\ current \in 0..MaxDeploys
    /\ pinned \in BOOLEAN
    /\ auto \in [Revs -> {"idle", "due", "read", "applied"}]
    /\ acts \in 0..MaxActs

Init ==
    /\ deployed = 0
    /\ status = [r \in Revs |-> "none"]
    /\ current = 0
    /\ previous = <<>>
    /\ pinned = FALSE
    /\ version = 0
    /\ auto = [r \in Revs |-> "idle"]
    /\ autoRead = [r \in Revs |-> NoRead]
    /\ seen = [r \in Revs |-> 0]
    /\ person = NoAct
    /\ acts = 0
    /\ wentBack = FALSE
    /\ overrode = FALSE
    /\ untold = {}
    /\ lost = 0
    /\ repeats = 0
    /\ replayed = FALSE

\* The alias moved to `to`, the one it served kept for rollback.
MoveTo(to) ==
    /\ current' = to
    /\ previous' = IF current = 0 THEN previous ELSE Trim(Append(previous, current))
    /\ version' = version + 1

Deploy ==
    /\ deployed < MaxDeploys
    /\ deployed' = deployed + 1
    /\ status' = [status EXCEPT ![deployed + 1] = "building"]
    /\ UNCHANGED <<current, previous, pinned, version, auto, autoRead, seen, person, acts, wentBack, overrode, report>>

\* A build finishes; a ready one is due its promotion, which the control plane that heard it carries out. One
\* that failed, or that the project's rules skipped, is due nothing.
Finish(r) ==
    /\ status[r] = "building"
    /\ \/ /\ status' = [status EXCEPT ![r] = "ready"]
          /\ auto' = [auto EXCEPT ![r] = "due"]
          /\ seen' = [seen EXCEPT ![r] = current]
          /\ untold' = untold \cup {r}
       \/ /\ \E ending \in {"failed", "skipped"} : status' = [status EXCEPT ![r] = ending]
          /\ UNCHANGED <<auto, seen, untold>>
    /\ UNCHANGED <<deployed, current, previous, pinned, version, autoRead, person, acts, wentBack, overrode, lost, repeats,
                   replayed>>

AutoRead(r) ==
    /\ auto[r] = "due"
    /\ auto' = [auto EXCEPT ![r] = "read"]
    /\ autoRead' = [autoRead EXCEPT ![r] = [version |-> version, current |-> current, pinned |-> pinned]]
    /\ UNCHANGED <<deployed, status, current, previous, pinned, version, seen, person, acts, wentBack, overrode, report>>

\* Whether build r goes live, decided on what the promotion read.
GoesLive(r) ==
    LET read == autoRead[r]
        than == IF Variant = "stale" THEN seen[r] ELSE read.current
    IN CASE Variant = "naive" -> r # read.current
         [] Variant = "nopin" -> r > than
         [] OTHER -> r > than /\ ~read.pinned

\* The compare-and-set: the alias is as it was read, or the promotion reads it again.
AutoApply(r) ==
    /\ auto[r] = "read"
    /\ IF autoRead[r].version # version
       THEN /\ auto' = [auto EXCEPT ![r] = "due"]
            /\ UNCHANGED <<current, previous, version, wentBack, overrode, replayed>>
       ELSE /\ auto' = [auto EXCEPT ![r] = "applied"]
            /\ IF GoesLive(r)
               THEN /\ MoveTo(r)
                    /\ wentBack' = (wentBack \/ r < current)
                    /\ overrode' = (overrode \/ pinned)
                    /\ replayed' = (replayed \/ r \notin untold)
               ELSE UNCHANGED <<current, previous, version, wentBack, overrode, replayed>>
    /\ UNCHANGED <<deployed, status, pinned, autoRead, seen, person, acts, untold, lost, repeats>>

\* The job queue is told, once production stands as the build leaves it: a write of its own.
Tell(r) ==
    /\ auto[r] = "applied"
    /\ auto' = [auto EXCEPT ![r] = "idle"]
    /\ untold' = untold \ {r}
    /\ UNCHANGED <<deployed, status, current, previous, pinned, version, autoRead, seen, person, acts, wentBack, overrode,
                   lost, repeats, replayed>>

\* The control plane carrying out build r's promotion stops, or its store fails.
Lose(r) ==
    /\ auto[r] # "idle"
    /\ lost < MaxLost
    /\ lost' = lost + 1
    /\ auto' = [auto EXCEPT ![r] = "idle"]
    /\ UNCHANGED <<deployed, status, current, previous, pinned, version, autoRead, seen, person, acts, wentBack, overrode,
                   untold, repeats, replayed>>

\* What a repeated report of build r, which is ready, does about its promotion.
Repeated(r) ==
    /\ auto' = IF CASE Variant = "once" -> FALSE [] Variant = "again" -> TRUE [] OTHER -> r \in untold
                 THEN [auto EXCEPT ![r] = "due"] ELSE auto
    /\ UNCHANGED <<deployed, status, current, previous, pinned, version, autoRead, seen, person, acts, wentBack, overrode,
                   untold, lost, replayed>>

\* The server was not answered, and reports again until it is.
Retry(r) == Ready(r) /\ auto[r] = "idle" /\ r \in untold /\ UNCHANGED repeats /\ Repeated(r)

\* It was, the answer was lost on its way, and it reports again.
Repeat(r) == Ready(r) /\ auto[r] = "idle" /\ r \notin untold /\ repeats < MaxRepeats /\ repeats' = repeats + 1 /\ Repeated(r)

ReadRollback ==
    /\ person = NoAct /\ acts < MaxActs
    /\ person' = [op |-> "rollback", target |-> 0, version |-> version]
    /\ acts' = acts + 1
    /\ UNCHANGED <<deployed, status, current, previous, pinned, version, auto, autoRead, seen, wentBack, overrode, report>>

ReadPromote(t) ==
    /\ person = NoAct /\ acts < MaxActs /\ Ready(t)
    /\ person' = [op |-> "promote", target |-> t, version |-> version]
    /\ acts' = acts + 1
    /\ UNCHANGED <<deployed, status, current, previous, pinned, version, auto, autoRead, seen, wentBack, overrode, report>>

\* A person's compare-and-set; on a conflict they are told, and may try again.
PersonApply ==
    /\ person # NoAct
    /\ person' = NoAct
    /\ IF person.version # version THEN UNCHANGED <<current, previous, pinned, version>>
       ELSE IF person.op = "rollback"
       THEN IF previous = <<>> THEN UNCHANGED <<current, previous, pinned, version>>
            ELSE /\ current' = Last(previous)
                 /\ previous' = SubSeq(previous, 1, Len(previous) - 1)
                 /\ pinned' = TRUE
                 /\ version' = version + 1
       ELSE IF person.target = current THEN UNCHANGED <<current, previous, pinned, version>>
       ELSE /\ MoveTo(person.target)
            /\ pinned' = FALSE
    /\ UNCHANGED <<deployed, status, auto, autoRead, seen, acts, wentBack, overrode, report>>

Next ==
    \/ Deploy
    \/ \E r \in Revs : Finish(r) \/ AutoRead(r) \/ AutoApply(r) \/ Tell(r) \/ Lose(r) \/ Retry(r) \/ Repeat(r) \/ ReadPromote(r)
    \/ ReadRollback \/ PersonApply

Fairness ==
    /\ WF_vars(Deploy)
    /\ \A r \in Revs : WF_vars(Finish(r)) /\ WF_vars(AutoRead(r)) /\ WF_vars(AutoApply(r)) /\ WF_vars(Tell(r))
                       /\ WF_vars(Retry(r))
    /\ WF_vars(PersonApply)

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* What must hold.                                                         *)
(***************************************************************************)

\* Production serves a ready revision, or nothing before the first.
ServesReady == current = 0 \/ status[current] = "ready"

\* A build finishing never takes production back to older code: a slow build of an earlier push stays a
\* deployment of its own, and production keeps the newer one.
NeverOlderOnItsOwn == ~wentBack

\* After a rollback, production stays where the person put it until a person promotes something.
RollbackHolds == ~overrode

\* A report repeated once the job queue was told moves nothing: a person who has put production
\* elsewhere since is not overruled by an answer lost on its way.
NeverReplays == ~replayed

NewestReady == IF \E r \in Revs : Ready(r) THEN CHOOSE r \in Revs : Ready(r) /\ \A s \in Revs : Ready(s) => s <= r
               ELSE 0

\* Left alone, production ends on the newest deploy that built, whatever order the builds finished in.
EndsOnNewest == <>[](acts > 0 \/ current = NewestReady)
=============================================================================
