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
(* The control plane may stop, or its store fail, once the job queue has   *)
(* the build's end and before its deployment does ("unsaid"), or once it   *)
(* is kept ready and before production has moved. The queue holds it as    *)
(* untold (JobQueue::told). The server's report was not answered then, and *)
(* comes again, which ends it; and the queue hands it out a minute later,  *)
(* for the server may be gone too. One kept ready is promoted then. One    *)
(* unsaid is built again: whether it was built or skipped, and what it     *)
(* runs, was in the report alone. A report repeated once the queue was     *)
(* told, its answer lost, moves nothing. A person who promotes a revision  *)
(* passes over the newer ones that stand ready: none of those goes live by *)
(* itself later, however late its promotion is made.                       *)
(*                                                                         *)
(* Variants: "naive" promotes every ready build as it finishes (the code   *)
(* before decision 0040); "nopin" checks newer but lets a build override a *)
(* rollback; "stale" checks newer against what production was when the    *)
(* build finished, not against the alias the compare-and-set read. "once"  *)
(* takes a repeated report as done whatever became of the first (the code  *)
(* before 21 December 2026); "again" promotes on every repeated report.    *)
(* "reports" has the queue hand out no build that succeeded, waiting for   *)
(* its server's report (the code before 22 December 2026); "guess" takes   *)
(* one whose report was lost for ready; "gives-way" lets a late promotion  *)
(* pass a person's own.                                                    *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    MaxDeploys,   \* production deploys in a behaviour
    MaxActs,      \* rollbacks and promotes a person makes, at most
    Keep,         \* earlier revisions the alias keeps for rollback
    MaxLost,      \* ends lost to a control plane that stopped, at most
    MaxRepeats,   \* reports repeated, at most
    MaxGone,      \* servers that stop with a report not answered, at once
    Variant       \* "safe", or one of those above

VARIABLES
    deployed,     \* deploys made so far: revisions 1..deployed
    status,       \* status[r]: "none", "building", "unsaid", "ready", "failed" or "skipped"
    made,         \* made[r]: what build r came to, which its server alone knows while it is unsaid
    current,      \* the revision production serves, or 0
    previous,     \* earlier revisions, oldest first, at most Keep of them
    pinned,       \* production was rolled back, and nothing has been promoted since
    passed,       \* the builds that stood ready, newer than the revision a person last promoted
    version,      \* bumped by every change to the alias
    auto,         \* auto[r]: build r's promotion: "idle", "due", "read" or "applied", the queue still to be told
    autoRead,     \* autoRead[r]: the alias build r's promotion read: [version, current, pinned, passed]
    seen,         \* seen[r]: production when build r finished ("stale" decides on this)
    person,       \* what a person read and means to do: [op, target, version, passes]
    acts,         \* rollbacks and promotes a person has started
    wentBack,     \* an automatic promotion moved production to an older revision
    overrode,     \* an automatic promotion moved production while it was rolled back
    overruled,    \* an automatic promotion moved production to a build a person had passed over
    untold,       \* builds that succeeded whose end has not been carried through, as the job queue holds them
    gone,         \* those whose server stopped, and reports no more
    lost,         \* ends lost so far
    repeats,      \* reports repeated so far
    replayed      \* a repeated report moved production, once the first had been carried out

alias == <<current, previous, pinned, passed, version>>
broken == <<wentBack, overrode, overruled, replayed>>
queue == <<untold, gone, lost, repeats>>
vars == <<deployed, status, made, alias, auto, autoRead, seen, person, acts, broken, queue>>

Revs == 1..MaxDeploys
NoRead == [version |-> 0, current |-> 0, pinned |-> FALSE, passed |-> {}]
NoAct == [op |-> "none", target |-> 0, version |-> 0, passes |-> {}]
Last(s) == s[Len(s)]
Trim(s) == IF Len(s) > Keep THEN SubSeq(s, Len(s) - Keep + 1, Len(s)) ELSE s
Ready(r) == r \in Revs /\ status[r] = "ready"

TypeOK ==
    /\ deployed \in 0..MaxDeploys
    /\ status \in [Revs -> {"none", "building", "unsaid", "ready", "failed", "skipped"}]
    /\ made \in [Revs -> {"none", "ready", "skipped"}]
    /\ current \in 0..MaxDeploys
    /\ pinned \in BOOLEAN /\ passed \subseteq Revs
    /\ auto \in [Revs -> {"idle", "due", "read", "applied"}]
    /\ acts \in 0..MaxActs
    /\ gone \subseteq untold

Init ==
    /\ deployed = 0
    /\ status = [r \in Revs |-> "none"] /\ made = [r \in Revs |-> "none"]
    /\ current = 0 /\ previous = <<>> /\ pinned = FALSE /\ passed = {} /\ version = 0
    /\ auto = [r \in Revs |-> "idle"] /\ autoRead = [r \in Revs |-> NoRead] /\ seen = [r \in Revs |-> 0]
    /\ person = NoAct /\ acts = 0
    /\ wentBack = FALSE /\ overrode = FALSE /\ overruled = FALSE /\ replayed = FALSE
    /\ untold = {} /\ gone = {} /\ lost = 0 /\ repeats = 0

\* The alias moved to `to`, the one it served kept for rollback.
MoveTo(to) ==
    /\ current' = to
    /\ previous' = IF current = 0 THEN previous ELSE Trim(Append(previous, current))
    /\ version' = version + 1

Deploy ==
    /\ deployed < MaxDeploys
    /\ deployed' = deployed + 1
    /\ status' = [status EXCEPT ![deployed + 1] = "building"]
    /\ UNCHANGED <<made, alias, auto, autoRead, seen, person, acts, broken, queue>>

\* Build r's deployment is kept as `as`: a ready one is due its promotion, which the control plane that kept it
\* carries out; one that failed, or that the project's rules skipped, is due nothing.
KeptAs(r, as) ==
    /\ status' = [status EXCEPT ![r] = as]
    /\ IF as = "ready"
       THEN /\ auto' = [auto EXCEPT ![r] = "due"]
            /\ seen' = [seen EXCEPT ![r] = current]
            /\ untold' = untold \cup {r}
            /\ UNCHANGED gone
       ELSE /\ untold' = untold \ {r} /\ gone' = gone \ {r}
            /\ UNCHANGED <<auto, seen>>

\* A build finishes, and the control plane that hears it keeps its deployment.
Finish(r) ==
    /\ status[r] = "building"
    /\ \E as \in {"ready", "failed", "skipped"} :
          /\ KeptAs(r, as)
          /\ made' = [made EXCEPT ![r] = IF as = "failed" THEN "none" ELSE as]
    /\ UNCHANGED <<deployed, alias, autoRead, person, acts, broken, lost, repeats>>

\* It finishes, and that control plane stops once the queue has its end: that it succeeded, and nothing more.
FinishUnsaid(r) ==
    /\ status[r] = "building" /\ lost < MaxLost
    /\ status' = [status EXCEPT ![r] = "unsaid"]
    /\ \E as \in {"ready", "skipped"} : made' = [made EXCEPT ![r] = as]
    /\ untold' = untold \cup {r}
    /\ lost' = lost + 1
    /\ UNCHANGED <<deployed, alias, auto, autoRead, seen, person, acts, broken, gone, repeats>>

AutoRead(r) ==
    /\ auto[r] = "due"
    /\ auto' = [auto EXCEPT ![r] = "read"]
    /\ autoRead' = [autoRead EXCEPT ![r] =
                       [version |-> version, current |-> current, pinned |-> pinned, passed |-> passed]]
    /\ UNCHANGED <<deployed, status, made, alias, seen, person, acts, broken, queue>>

\* Whether build r goes live, decided on what the promotion read.
GoesLive(r) ==
    LET read == autoRead[r]
        than == IF Variant = "stale" THEN seen[r] ELSE read.current
    IN CASE Variant = "naive" -> r # read.current
         [] Variant = "nopin" -> r > than
         [] Variant \in {"again", "gives-way"} -> r > than /\ ~read.pinned
         [] OTHER -> r > than /\ ~read.pinned /\ r \notin read.passed

\* The compare-and-set: the alias is as it was read, or the promotion reads it again.
AutoApply(r) ==
    /\ auto[r] = "read"
    /\ IF autoRead[r].version # version
       THEN /\ auto' = [auto EXCEPT ![r] = "due"]
            /\ UNCHANGED <<alias, broken>>
       ELSE /\ auto' = [auto EXCEPT ![r] = "applied"]
            /\ IF GoesLive(r)
               THEN /\ MoveTo(r)
                    /\ wentBack' = (wentBack \/ r < current)
                    /\ overrode' = (overrode \/ pinned)
                    /\ overruled' = (overruled \/ r \in passed)
                    /\ replayed' = (replayed \/ r \notin untold)
                    /\ UNCHANGED <<pinned, passed>>
               ELSE UNCHANGED <<alias, broken>>
    /\ UNCHANGED <<deployed, status, made, autoRead, seen, person, acts, queue>>

\* The job queue is told, once production stands as the build leaves it: a write of its own.
Tell(r) ==
    /\ auto[r] = "applied"
    /\ auto' = [auto EXCEPT ![r] = "idle"]
    /\ untold' = untold \ {r} /\ gone' = gone \ {r}
    /\ UNCHANGED <<deployed, status, made, alias, autoRead, seen, person, acts, broken, lost, repeats>>

\* The control plane carrying out build r's promotion stops, or its store fails.
Lose(r) ==
    /\ auto[r] # "idle"
    /\ lost < MaxLost
    /\ lost' = lost + 1
    /\ auto' = [auto EXCEPT ![r] = "idle"]
    /\ UNCHANGED <<deployed, status, made, alias, autoRead, seen, person, acts, broken, untold, gone, repeats>>

\* The server that built r stops for good, its report not answered.
Stop(r) ==
    /\ r \in untold \ gone /\ Cardinality(gone) < MaxGone
    /\ gone' = gone \cup {r}
    /\ UNCHANGED <<deployed, status, made, alias, auto, autoRead, seen, person, acts, broken, untold, lost, repeats>>

\* What a repeated report of build r, which is ready, does about its promotion.
Repeated(r) ==
    /\ auto' = IF CASE Variant = "once" -> FALSE [] Variant = "again" -> TRUE [] OTHER -> r \in untold
                 THEN [auto EXCEPT ![r] = "due"] ELSE auto
    /\ UNCHANGED <<deployed, status, made, alias, autoRead, seen, person, acts, broken, untold, gone, lost>>

\* The server was not answered, and reports again until it is.
Retry(r) ==
    /\ r \in untold \ gone /\ auto[r] = "idle"
    /\ UNCHANGED repeats
    /\ \/ Ready(r) /\ Repeated(r)
       \/ /\ status[r] = "unsaid" /\ KeptAs(r, made[r])
          /\ UNCHANGED <<deployed, made, alias, autoRead, person, acts, broken, lost>>

\* It was, the answer was lost on its way, and it reports again.
Repeat(r) ==
    /\ Ready(r) /\ auto[r] = "idle" /\ r \notin untold
    /\ repeats < MaxRepeats /\ repeats' = repeats + 1
    /\ Repeated(r)

\* The queue hands out a build nobody told it of, whatever became of its server: one kept ready is due its promotion,
\* and one unsaid is queued to be built again.
HandOut(r) ==
    /\ Variant \notin {"once", "reports"}
    /\ r \in untold /\ auto[r] = "idle"
    /\ \/ /\ Ready(r)
          /\ auto' = [auto EXCEPT ![r] = "due"]
          /\ UNCHANGED <<status, made, seen, untold, gone>>
       \/ /\ status[r] = "unsaid" /\ Variant = "guess"
          /\ KeptAs(r, "ready")
          /\ UNCHANGED made
       \/ /\ status[r] = "unsaid" /\ Variant # "guess"
          /\ status' = [status EXCEPT ![r] = "building"]
          /\ made' = [made EXCEPT ![r] = "none"]
          /\ untold' = untold \ {r} /\ gone' = gone \ {r}
          /\ UNCHANGED <<auto, seen>>
    /\ UNCHANGED <<deployed, alias, autoRead, person, acts, broken, lost, repeats>>

ReadRollback ==
    /\ person = NoAct /\ acts < MaxActs
    /\ person' = [op |-> "rollback", target |-> 0, version |-> version, passes |-> {}]
    /\ acts' = acts + 1
    /\ UNCHANGED <<deployed, status, made, alias, auto, autoRead, seen, broken, queue>>

ReadPromote(t) ==
    /\ person = NoAct /\ acts < MaxActs /\ Ready(t)
    /\ person' = [op |-> "promote", target |-> t, version |-> version, passes |-> {r \in Revs : Ready(r) /\ r > t}]
    /\ acts' = acts + 1
    /\ UNCHANGED <<deployed, status, made, alias, auto, autoRead, seen, broken, queue>>

\* A person's compare-and-set; on a conflict they are told, and may try again.
PersonApply ==
    /\ person # NoAct
    /\ person' = NoAct
    /\ IF person.version # version THEN UNCHANGED alias
       ELSE IF person.op = "rollback"
       THEN IF previous = <<>> THEN UNCHANGED alias
            ELSE /\ current' = Last(previous)
                 /\ previous' = SubSeq(previous, 1, Len(previous) - 1)
                 /\ pinned' = TRUE
                 /\ version' = version + 1
                 /\ UNCHANGED passed
       ELSE IF person.target = current THEN UNCHANGED alias
       ELSE /\ MoveTo(person.target)
            /\ pinned' = FALSE
            /\ passed' = person.passes
    /\ UNCHANGED <<deployed, status, made, auto, autoRead, seen, acts, broken, queue>>

Next ==
    \/ Deploy
    \/ \E r \in Revs : \/ Finish(r) \/ FinishUnsaid(r) \/ AutoRead(r) \/ AutoApply(r) \/ Tell(r) \/ Lose(r) \/ Stop(r)
                       \/ Retry(r) \/ Repeat(r) \/ HandOut(r) \/ ReadPromote(r)
    \/ ReadRollback \/ PersonApply

Fairness ==
    /\ WF_vars(Deploy)
    /\ \A r \in Revs : WF_vars(Finish(r)) /\ WF_vars(AutoRead(r)) /\ WF_vars(AutoApply(r)) /\ WF_vars(Tell(r))
                       /\ WF_vars(Retry(r)) /\ WF_vars(HandOut(r))
    /\ WF_vars(PersonApply)

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* What must hold.                                                         *)
(***************************************************************************)

\* Production serves a ready revision that somebody built, or nothing before the first.
ServesReady == current = 0 \/ (status[current] = "ready" /\ made[current] = "ready")

\* A build finishing never takes production back to older code: a slow build of an earlier push stays a
\* deployment of its own, and production keeps the newer one.
NeverOlderOnItsOwn == ~wentBack

\* After a rollback, production stays where the person put it until a person promotes something.
RollbackHolds == ~overrode

\* No build that stood ready as a person promoted an older revision takes production from it by itself.
PromoteHolds == ~overruled

\* A report repeated once the job queue was told moves nothing: a person who has put production
\* elsewhere since is not overruled by an answer lost on its way.
NeverReplays == ~replayed

NewestReady == IF \E r \in Revs : Ready(r) THEN CHOOSE r \in Revs : Ready(r) /\ \A s \in Revs : Ready(s) => s <= r
               ELSE 0

\* Left alone, production ends on the newest deploy that built, whatever order the builds finished in.
EndsOnNewest == <>[](acts > 0 \/ current = NewestReady)

\* Every build that succeeded is carried through in the end, and the queue lets go of it, whoever stops on the way.
EveryEndIsTold == \A r \in Revs : (r \in untold) ~> (r \notin untold)
=============================================================================
