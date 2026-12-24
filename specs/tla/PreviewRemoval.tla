--------------------------- MODULE PreviewRemoval ---------------------------
(***************************************************************************)
(* When a branch's preview goes, and what never goes with it (decision     *)
(* 0258; crates/application/src/deployments.rs, `deploy_push` in           *)
(* builds.rs, `push` in bins/control-plane/src/http/github.rs).            *)
(*                                                                         *)
(* One project with one preview branch. GitHub says that the branch was    *)
(* pushed or deleted, each delivery once or more. A push calls a waiting   *)
(* removal off, looks at the branch's newest deployment, and writes one of *)
(* its own. A deletion writes down the newest deployment there is, and 7   *)
(* days later a pass removes all up to that one. A person removes them at  *)
(* once: the request reads the newest, then removes all up to it. A        *)
(* removal marks deployments in one transaction that also moves the        *)
(* production alias's version on.                                          *)
(*                                                                         *)
(* A removed deployment that production neither serves nor can be rolled   *)
(* back to (`ProductionAlias::retains`) is gone, for good. The server      *)
(* asks which of its builds are gone, and deletes those. Passes over the   *)
(* team's bucket delete a gone deployment's archive, and once more a day   *)
(* after the first time, since one may be on its way: it is sent by a URL  *)
(* that works for 15 minutes, given only for a deployment that is not      *)
(* gone.                                                                   *)
(*                                                                         *)
(* All but the server's work is done by the control planes, one thing at a *)
(* time each here, and each may stop between any two steps. A write to the *)
(* alias is a compare-and-set on its version: whatever moves the version   *)
(* sends every promote and rollback that read it before back to the start. *)
(*                                                                         *)
(* Flaw is "none", or the one thing done wrong:                            *)
(* "by-name": the 7 days over, the branch's deployments are removed by its *)
(*   name alone, whatever was deployed since.                              *)
(* "trusting": that pass removes what it read as due a step before,        *)
(*   without looking whether the removal still waits.                      *)
(* "called-off-once": a push calls a waiting removal off as it arrives,    *)
(*   and not again as it writes its deployment.                            *)
(* "quiet": a push that builds nothing leaves a waiting removal waiting.   *)
(* "redeployed": a changed variable deploys a preview again though its     *)
(*   removal waits.                                                        *)
(* "same-commit": a push counts as delivered twice though the deployment   *)
(*   of its commit was removed.                                            *)
(* "unnoticed": a removal leaves the alias's version as it is.             *)
(* "read-first": a promote reads the deployment before the alias.          *)
(* "unfiltered": the routing tables are made without looking at what was   *)
(*   removed.                                                              *)
(* "hasty": a removed deployment's build is deleted though production      *)
(*   keeps it.                                                             *)
(* "once": the bucket is cleared once and never looked at again.           *)
(* "since-removal": the day until the bucket's last pass is counted from   *)
(*   the removal, not from the first pass that found it gone.              *)
(***************************************************************************)
EXTENDS Integers, Sequences, FiniteSets

CONSTANTS
    Most,       \* the most deployments the branch ever has
    Planes,     \* the control planes
    Keep,       \* earlier revisions the alias keeps for rollback
    Parts,      \* what happens beside a person deploying and removing: any of "github", "production" and "builds"
    Flaw

VARIABLES
    made,       \* how many deployments the branch has had: they are 1..made, in the order they were made
    status,     \* status[r]: "none" (not made yet), "building", "ready", or "failed" (or skipped)
    commit,     \* commit[r]: the first deployment that was of its commit
    byhand,     \* byhand[r]: a person asked for it, or it is one such deployed again
    removed,    \* removed[r]: it was marked removed
    server,     \* server[r]: its build on the server is "none", "there" or "deleted"
    archive,    \* archive[r]: its archive in the bucket is "none", "sending", "there" or "deleted"
    swept,      \* swept[r]: the bucket's passes over it: "no", "once", "day" (one has passed since), or "done"
    current,    \* the revision production serves, or None
    previous,   \* those it served before, oldest first, at most Keep of them
    waits,      \* the removal that waits: the newest deployment it takes, or 0
    due,        \* its 7 days are over
    job,        \* job[p]: what a control plane is doing, and of which deployment or commit
    told,       \* a deployment the server was told is gone, which it is about to delete, or 0
    word,       \* what GitHub last said of the branch: "none", "pushed", "quiet" (it builds nothing), "deleted"
    stands,     \* the deployment the last word is answered by, once a push is answered, or 0
    excused,    \* a person removed that one since
    before      \* the newest deployment there was when the branch was last said to be deleted

alias == <<current, previous>>
builds == <<server, archive, swept>>
deployments == <<made, status, commit, byhand>>
github == <<word, stands, excused, before>>
vars == <<deployments, removed, builds, alias, waits, due, job, told, github>>

None == -1
Main == 0       \* production's own deployment, of another branch: always ready, never removed
Deployments == 1..Most
Idle == [does |-> "idle", of |-> 0, saw |-> "no"]
Doing(what, of) == [does |-> what, of |-> of, saw |-> "no"]

Range(s) == {s[i] : i \in 1..Len(s)}
Trim(s) == IF Len(s) > Keep THEN SubSeq(s, Len(s) - Keep + 1, Len(s)) ELSE s
Max(S) == CHOOSE x \in S : \A y \in S : y <= x

Retained == {current} \cup Range(previous)
Gone(r) == r \in Deployments /\ removed[r] /\ r \notin Retained
\* What the server and the bucket's passes take for gone.
MayDelete(r) == IF Flaw = "hasty" THEN removed[r] ELSE Gone(r)

Live == {r \in 1..made : ~removed[r]}
\* What a routing table names at the branch's address: its newest ready deployment that is not removed.
Named == {r \in 1..made : status[r] = "ready" /\ (Flaw = "unfiltered" \/ ~removed[r])}
Address == IF Named = {} THEN None ELSE Max(Named)

Init ==
    /\ made = 0
    /\ status = [r \in Deployments |-> "none"]
    /\ commit = [r \in Deployments |-> 0]
    /\ byhand = [r \in Deployments |-> FALSE]
    /\ removed = [r \in Deployments |-> FALSE]
    /\ server = [r \in Deployments |-> "none"]
    /\ archive = [r \in Deployments |-> "none"]
    /\ swept = [r \in Deployments |-> "no"]
    /\ current = None
    /\ previous = <<>>
    /\ waits = 0
    /\ due = FALSE
    /\ job = [p \in Planes |-> Idle]
    /\ told = 0
    /\ word = "none"
    /\ stands = 0
    /\ excused = FALSE
    /\ before = 0

-----------------------------------------------------------------------------
\* GitHub says something, and deployments are made.

\* A deployment is made if there is room for it beside those the pushes in hand may still make.
Room == made + Cardinality({p \in Planes : job[p].does \in {"push", "add"}}) < Most

Make(of, hand) ==
    /\ made' = made + 1
    /\ status' = [status EXCEPT ![made + 1] = "building"]
    /\ commit' = [commit EXCEPT ![made + 1] = IF of = 0 THEN made + 1 ELSE of]
    /\ byhand' = [byhand EXCEPT ![made + 1] = hand]

CallOff == waits' = 0 /\ due' = FALSE

\* A push arrives, of a commit the branch had before (delivered twice, or the branch brought back) or of a new one (0).
\* Before anything else it calls a waiting removal off.
Push(p, of) ==
    /\ "github" \in Parts
    /\ job[p] = Idle
    /\ Room
    /\ CallOff
    /\ job' = [job EXCEPT ![p] = Doing("push", of)]
    /\ word' = "pushed" /\ stands' = 0 /\ excused' = FALSE /\ before' = 0
    /\ UNCHANGED <<deployments, removed, builds, alias, told>>

\* It looks at the branch's newest deployment that is not removed: if that is of its commit and did not fail, it is
\* answered by that one; else it goes on to make its own.
PushLooks(p) ==
    LET among == IF Flaw = "same-commit" THEN 1..made ELSE Live
        same == among # {} /\ commit[Max(among)] = job[p].of /\ status[Max(among)] # "failed" IN
    /\ job[p].does = "push"
    /\ job' = [job EXCEPT ![p] = IF same THEN Idle ELSE Doing("add", job[p].of)]
    /\ IF same /\ word = "pushed"
       THEN stands' = Max(among) /\ excused' = FALSE
       ELSE UNCHANGED <<stands, excused>>
    /\ UNCHANGED <<deployments, removed, builds, alias, waits, due, told, word, before>>

\* It writes its deployment, and in the same transaction calls off a removal that began to wait since it arrived. Of
\* two deliveries handled at once, the one that wrote last is the last word.
PushAdds(p) ==
    /\ job[p].does = "add"
    /\ Make(job[p].of, FALSE)
    /\ IF Flaw = "called-off-once" THEN UNCHANGED <<waits, due>> ELSE CallOff
    /\ job' = [job EXCEPT ![p] = Idle]
    /\ word' = "pushed" /\ stands' = made + 1 /\ excused' = FALSE /\ before' = 0
    /\ UNCHANGED <<removed, builds, alias, told>>

\* A push that builds nothing (auto-deploy off, previews off, the plan or a takedown holds it) calls it off too.
QuietPush ==
    /\ "github" \in Parts
    /\ IF Flaw = "quiet" THEN UNCHANGED <<waits, due>> ELSE CallOff
    /\ word' = "quiet" /\ stands' = 0 /\ excused' = FALSE /\ before' = 0
    /\ UNCHANGED <<deployments, removed, builds, alias, job, told>>

\* The push that says the branch was deleted. One statement reads the newest deployment and writes it down, unless a
\* removal waits already: delivered twice, it keeps the first day.
Deletion ==
    /\ "github" \in Parts
    /\ IF waits = 0 THEN waits' = made /\ due' = FALSE ELSE UNCHANGED <<waits, due>>
    /\ word' = "deleted" /\ stands' = 0 /\ excused' = FALSE
    /\ before' = IF word # "deleted" \/ waits = 0 THEN made ELSE before
    /\ UNCHANGED <<deployments, removed, builds, alias, job, told>>

\* A person deploys the branch by hand. It is theirs to remove: no waiting removal takes it.
DeployByHand ==
    /\ Room
    /\ Make(0, TRUE)
    /\ UNCHANGED <<removed, builds, alias, waits, due, job, told, github>>

\* A changed variable deploys the branch's newest deployment again, unless a removal waits for the branch.
DeployAgain ==
    /\ "github" \in Parts
    /\ Room
    /\ Live # {}
    /\ waits = 0 \/ Flaw = "redeployed"
    /\ Make(commit[Max(Live)], byhand[Max(Live)])
    /\ UNCHANGED <<removed, builds, alias, waits, due, job, told, github>>

\* A build ends, whether or not its deployment was removed meanwhile.
Build(r) ==
    /\ status[r] = "building"
    /\ \/ status' = [status EXCEPT ![r] = "ready"] /\ server' = [server EXCEPT ![r] = "there"]
       \/ status' = [status EXCEPT ![r] = "failed"] /\ UNCHANGED server
    /\ UNCHANGED <<made, commit, byhand, removed, archive, swept, alias, waits, due, job, told, github>>

-----------------------------------------------------------------------------
\* Removing.

\* The alias's version moves on: every promote and rollback that read it is refused its write, and starts over.
Refused(jobs) == [p \in Planes |-> IF jobs[p].does \in {"look", "promote", "rollback"} THEN Idle ELSE jobs[p]]

\* One transaction marks the deployments up to `newest`, and moves the alias's version on.
Remove(p, newest) ==
    LET after == [job EXCEPT ![p] = Idle] IN
    /\ removed' = [r \in Deployments |-> removed[r] \/ r \in 1..newest]
    /\ job' = IF Flaw = "unnoticed" THEN after ELSE Refused(after)

\* Asked again once all are removed, it marks nothing more.
PersonAsks(p) ==
    /\ job[p] = Idle
    /\ made # 0
    /\ job' = [job EXCEPT ![p] = Doing("remove", made)]
    /\ UNCHANGED <<deployments, removed, builds, alias, waits, due, told, github>>

PersonRemoves(p) ==
    /\ job[p].does = "remove"
    /\ Remove(p, job[p].of)
    /\ excused' = (excused \/ stands \in 1..job[p].of)
    /\ UNCHANGED <<deployments, builds, alias, waits, due, told, word, stands, before>>

WeekPasses ==
    /\ waits # 0 /\ ~due
    /\ due' = TRUE
    /\ UNCHANGED <<deployments, removed, builds, alias, waits, job, told, github>>

PassReads(p) ==
    /\ job[p] = Idle
    /\ waits # 0 /\ due
    /\ job' = [job EXCEPT ![p] = Doing("pass", waits)]
    /\ UNCHANGED <<deployments, removed, builds, alias, waits, due, told, github>>

\* One transaction takes the removal if it still waits and is due, and removes the deployments up to the one it names.
PassRemoves(p) ==
    /\ job[p].does = "pass"
    /\ IF Flaw = "trusting" \/ (waits # 0 /\ due)
       THEN /\ Remove(p, CASE Flaw = "by-name" -> made [] Flaw = "trusting" -> job[p].of [] OTHER -> waits)
            /\ CallOff
       ELSE job' = [job EXCEPT ![p] = Idle] /\ UNCHANGED <<removed, waits, due>>
    /\ UNCHANGED <<deployments, builds, alias, told, github>>

-----------------------------------------------------------------------------
\* Production.

MayServe(r) == IF r = Main THEN TRUE ELSE status[r] = "ready" /\ ~Gone(r)

\* A promote, or a build going live as it ends, reads the alias, then the deployment, then writes the alias. The model
\* lets any deployment of the branch be promoted, as production's own build of one (decision 0248) or not.
PromoteReads(p, r) ==
    /\ "production" \in Parts
    /\ job[p] = Idle
    /\ r # current /\ MayServe(r)
    /\ job' = [job EXCEPT ![p] = Doing(IF Flaw = "read-first" THEN "found" ELSE "look", r)]
    /\ UNCHANGED <<deployments, removed, builds, alias, waits, due, told, github>>

PromoteLooks(p) ==
    /\ \/ job[p].does = "look" /\ MayServe(job[p].of)
       \/ job[p].does = "found" /\ job[p].of # current    \* the deployment read already, now the alias
    /\ job' = [job EXCEPT ![p] = Doing("promote", job[p].of)]
    /\ UNCHANGED <<deployments, removed, builds, alias, waits, due, told, github>>

PromoteWrites(p) ==
    /\ job[p].does = "promote"
    /\ current' = job[p].of
    /\ previous' = IF current = None THEN previous ELSE Trim(Append(previous, current))
    /\ job' = Refused(job)
    /\ UNCHANGED <<deployments, removed, builds, waits, due, told, github>>

RollbackReads(p) ==
    /\ "production" \in Parts
    /\ job[p] = Idle
    /\ previous # <<>>
    /\ job' = [job EXCEPT ![p] = Doing("rollback", previous[Len(previous)])]
    /\ UNCHANGED <<deployments, removed, builds, alias, waits, due, told, github>>

RollbackWrites(p) ==
    /\ job[p].does = "rollback"
    /\ current' = job[p].of
    /\ previous' = SubSeq(previous, 1, Len(previous) - 1)
    /\ job' = Refused(job)
    /\ UNCHANGED <<deployments, removed, builds, waits, due, told, github>>

-----------------------------------------------------------------------------
\* Builds go: from the server, and from the bucket.

ServerAsks(r) ==
    /\ "builds" \in Parts
    /\ told = 0
    /\ server[r] = "there" /\ MayDelete(r)
    /\ told' = r
    /\ UNCHANGED <<deployments, removed, builds, alias, waits, due, job, github>>

ServerDeletes ==
    /\ told # 0
    /\ server' = [server EXCEPT ![told] = "deleted"]
    /\ told' = 0
    /\ UNCHANGED <<deployments, removed, archive, swept, alias, waits, due, job, github>>

\* The server sends a build it has, at once or once the bucket is back, if the control plane seals it.
ServerSends(r) ==
    /\ "builds" \in Parts
    /\ server[r] = "there" /\ archive[r] = "none" /\ ~MayDelete(r)
    /\ archive' = [archive EXCEPT ![r] = "sending"]
    /\ UNCHANGED <<deployments, removed, server, swept, alias, waits, due, job, told, github>>

Arrives(r) ==
    /\ archive[r] = "sending"
    /\ archive' = [archive EXCEPT ![r] = "there"]
    /\ UNCHANGED <<deployments, removed, server, swept, alias, waits, due, job, told, github>>

SweepReads(p, r) ==
    /\ "builds" \in Parts
    /\ job[p] = Idle
    /\ MayDelete(r) /\ swept[r] \in {"no", "day"}
    /\ job' = [job EXCEPT ![p] = [does |-> "clear", of |-> r, saw |-> swept[r]]]
    /\ UNCHANGED <<deployments, removed, builds, alias, waits, due, told, github>>

SweepClears(p) ==
    LET r == job[p].of IN
    /\ job[p].does = "clear"
    /\ archive' = [archive EXCEPT ![r] = IF @ = "there" THEN "deleted" ELSE @]
    /\ job' = [job EXCEPT ![p].does = "note"]
    /\ UNCHANGED <<deployments, removed, server, swept, alias, waits, due, told, github>>

\* It notes the pass, unless another noted one since it read.
SweepNotes(p) ==
    LET r == job[p].of IN
    /\ job[p].does = "note"
    /\ swept' = [swept EXCEPT ![r] = IF @ # job[p].saw THEN @
                                     ELSE IF @ = "day" \/ Flaw = "once" THEN "done" ELSE "once"]
    /\ job' = [job EXCEPT ![p] = Idle]
    /\ UNCHANGED <<deployments, removed, server, archive, alias, waits, due, told, github>>

\* A day passes since the first pass. What was on its way by a URL given before has arrived by then.
DayPasses(r) ==
    /\ "builds" \in Parts
    /\ \/ swept[r] = "once"
       \/ Flaw = "since-removal" /\ swept[r] = "no" /\ removed[r]
    /\ archive[r] # "sending"
    /\ swept' = [swept EXCEPT ![r] = "day"]
    /\ UNCHANGED <<deployments, removed, server, archive, alias, waits, due, job, told, github>>

-----------------------------------------------------------------------------
\* A control plane stops. What it was doing is never finished; a push it had in hand is never answered.
Stop(p) ==
    /\ job[p] # Idle
    /\ job' = [job EXCEPT ![p] = Idle]
    /\ UNCHANGED <<deployments, removed, builds, alias, waits, due, told, github>>

\* It takes the next step of what it does.
GoesOn(p) ==
    \/ PushLooks(p) \/ PushAdds(p) \/ PersonRemoves(p) \/ PassRemoves(p)
    \/ PromoteLooks(p) \/ PromoteWrites(p) \/ RollbackWrites(p) \/ SweepClears(p) \/ SweepNotes(p)

Next ==
    \/ \E p \in Planes :
        \/ \E of \in {0} \cup {commit[r] : r \in 1..made} : Push(p, of)
        \/ \E r \in {Main} \cup 1..made : PromoteReads(p, r)
        \/ \E r \in 1..made : SweepReads(p, r)
        \/ PersonAsks(p) \/ PassReads(p) \/ RollbackReads(p)
        \/ GoesOn(p) \/ Stop(p)
    \/ QuietPush \/ Deletion \/ DeployByHand \/ DeployAgain \/ WeekPasses
    \/ \E r \in Deployments : Build(r) \/ ServerAsks(r) \/ ServerSends(r) \/ Arrives(r) \/ DayPasses(r)
    \/ ServerDeletes

Spec == Init /\ [][Next]_vars
=============================================================================
