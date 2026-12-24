--------------------------- MODULE PreviewRemoval ---------------------------
(***************************************************************************)
(* When a branch's preview goes, and what never goes with it (decision     *)
(* 0258; crates/application/src/deployments.rs, `deploy_push` in           *)
(* builds_pushed.rs, crates/ports/src/deleted_branches.rs, `push` in       *)
(* bins/control-plane/src/http/github.rs).                                 *)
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
(* A promoted preview is built again as production's (decision 0248), a    *)
(* deployment of the same branch that production waits for. No removal     *)
(* marks that one: it never answers at the branch's address.               *)
(*                                                                         *)
(* All but the server's work is done by the control planes, one thing at a *)
(* time each here, and each may stop between any two steps. A write to the *)
(* alias is a compare-and-set on its version: whatever moves the version   *)
(* sends every promote and rollback that read it before back to the start. *)
(*                                                                         *)
(* Flaw is "none", or the one thing done wrong:                            *)
(* "by-name": the 7 days over, the branch's deployments are removed by its *)
(*   name alone, whatever was deployed since.                              *)
(* "asked-by-name": a person's request removes the branch's deployments by  *)
(*   its name alone, not up to the newest it read.                         *)
(* "trusting": that pass removes what it read as due a step before,        *)
(*   without looking whether the removal still waits.                      *)
(* "any-request": that pass takes as much as a person's request that is in  *)
(*   hand at the same time.                                                *)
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
(* "marked": a removal marks production's builds of a promoted preview     *)
(*   too.                                                                  *)
(* "copied": production's build of a preview begins as that preview is     *)
(*   now, removed with it.                                                 *)
(* "once": the bucket is cleared once and never looked at again.           *)
(* "since-removal": the day until the bucket's last pass is counted from   *)
(*   the removal, not from the first pass that found it gone.              *)
(***************************************************************************)
EXTENDS PreviewRemovalState

-----------------------------------------------------------------------------
\* GitHub says something, and deployments are made.

\* A deployment is made if there is room for it beside those the pushes in hand may still make.
Room == made + Cardinality({p \in Planes : job[p].does \in {"push", "add", "start"}}) < Most

\* `preview` is what production's build is made of, or 0.
Make(of, hand, preview) ==
    /\ made' = made + 1
    /\ status' = [status EXCEPT ![made + 1] = "building"]
    /\ commit' = [commit EXCEPT ![made + 1] = IF of = 0 THEN made + 1 ELSE of]
    /\ byhand' = [byhand EXCEPT ![made + 1] = hand]
    /\ from' = [from EXCEPT ![made + 1] = preview]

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
    LET among == IF Flaw = "same-commit" THEN Previews ELSE Live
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
    /\ Make(job[p].of, FALSE, 0)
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
    /\ Make(0, TRUE, 0)
    /\ UNCHANGED <<removed, builds, alias, waits, due, job, told, github>>

\* A changed variable deploys the branch's newest deployment again, unless a removal waits for the branch.
DeployAgain ==
    /\ "github" \in Parts
    /\ Room
    /\ Live # {}
    /\ waits = 0 \/ Flaw = "redeployed"
    /\ Make(commit[Max(Live)], byhand[Max(Live)], 0)
    /\ UNCHANGED <<removed, builds, alias, waits, due, job, told, github>>

\* A build ends, whether or not its deployment was removed meanwhile.
Build(r) ==
    /\ status[r] = "building"
    /\ \/ status' = [status EXCEPT ![r] = "ready"] /\ server' = [server EXCEPT ![r] = "there"]
       \/ status' = [status EXCEPT ![r] = "failed"] /\ UNCHANGED server
    /\ UNCHANGED <<made, commit, byhand, from, removed, archive, swept, alias, waits, due, job, told, github>>

-----------------------------------------------------------------------------
\* Removing.

\* The alias's version moves on: every promote and rollback that read it is refused its write, and starts over.
Refused(jobs) == [p \in Planes |-> IF jobs[p].does \in {"look", "promote", "rollback"} THEN Idle ELSE jobs[p]]

\* One transaction marks the branch's previews up to `newest`, and moves the alias's version on.
Remove(p, newest) ==
    LET after == [job EXCEPT ![p] = Idle] IN
    /\ removed' = [r \in Deployments |-> removed[r] \/ (r \in 1..newest /\ (from[r] = 0 \/ Flaw = "marked"))]
    /\ job' = IF Flaw = "unnoticed" THEN after ELSE Refused(after)

\* Asked again once all are removed, it marks nothing more.
PersonAsks(p) ==
    /\ job[p] = Idle
    /\ made # 0
    /\ job' = [job EXCEPT ![p] = Doing("remove", made)]
    /\ UNCHANGED <<deployments, removed, builds, alias, waits, due, told, github>>

PersonRemoves(p) ==
    /\ job[p].does = "remove"
    /\ Remove(p, IF Flaw = "asked-by-name" THEN made ELSE job[p].of)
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

Asking == {q \in Planes : job[q].does = "remove"}

\* One transaction takes the removal if it still waits and is due, and removes the deployments up to the one it names.
PassRemoves(p) ==
    /\ job[p].does = "pass"
    /\ IF Flaw = "trusting" \/ (waits # 0 /\ due)
       THEN /\ Remove(p, CASE Flaw = "by-name" -> made
                             [] Flaw = "trusting" -> job[p].of
                             [] Flaw = "any-request" -> Max({waits} \cup {job[q].of : q \in Asking})
                             [] OTHER -> waits)
            /\ CallOff
       ELSE job' = [job EXCEPT ![p] = Idle] /\ UNCHANGED <<removed, waits, due>>
    /\ UNCHANGED <<deployments, builds, alias, told, github>>

-----------------------------------------------------------------------------
\* Production.

MayServe(r) == IF r = Main THEN TRUE ELSE status[r] = "ready" /\ ~Gone(r)

\* A promote, or a build going live as it ends, reads the alias, then the deployment, then writes the alias. Production
\* is pointed at a deployment of the branch as it is when it was made as production's: its build of a preview, or one
\* from when the branch was the production branch. Any one here may be such a one.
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
    /\ wanted' = IF job[p].of = wanted THEN wanted ELSE 0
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
    /\ wanted' = 0
    /\ job' = Refused(job)
    /\ UNCHANGED <<deployments, removed, builds, waits, due, told, github>>

\* A person promotes a preview: its commit is built again as production's. One that is gone is refused.
PreviewReads(p, r) ==
    /\ "promotes" \in Parts
    /\ job[p] = Idle
    /\ Room
    /\ from[r] = 0 /\ MayServe(r)
    /\ job' = [job EXCEPT ![p] = Doing("start", r)]
    /\ UNCHANGED <<deployments, removed, builds, alias, waits, due, told, github>>

\* Production's build of a preview (`start_promoted`): of its commit and branch, and never removed, whatever became of
\* the preview.
MakeOf(preview) ==
    /\ Make(commit[preview], FALSE, preview)
    /\ removed' = IF Flaw = "copied" THEN [removed EXCEPT ![made + 1] = removed[preview]] ELSE removed

PreviewStarts(p) ==
    /\ job[p].does = "start"
    /\ MakeOf(job[p].of)
    /\ job' = [job EXCEPT ![p] = Doing("await", made + 1)]
    /\ UNCHANGED <<builds, alias, waits, due, told, github>>

\* One write of the alias says that production waits for the build (`await_build`), unless it serves a newer one by now.
PreviewAwaits(p) ==
    /\ job[p].does = "await"
    /\ wanted' = IF current > job[p].of THEN 0 ELSE job[p].of
    /\ job' = Refused([job EXCEPT ![p] = Idle])
    /\ UNCHANGED <<deployments, removed, builds, current, previous, waits, due, told, github>>

\* A changed variable, or a rotated key, deploys again what a person promoted, while that choice stands. It is made of
\* the preview once more, which may be removed by now.
DeployPromotedAgain ==
    /\ "promotes" \in Parts
    /\ Room
    /\ wanted # 0
    /\ MakeOf(from[wanted])
    /\ wanted' = made + 1
    /\ UNCHANGED <<builds, current, previous, waits, due, job, told, github>>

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
    \/ PromoteLooks(p) \/ PromoteWrites(p) \/ RollbackWrites(p) \/ PreviewStarts(p) \/ PreviewAwaits(p)
    \/ SweepClears(p) \/ SweepNotes(p)

Next ==
    \/ \E p \in Planes :
        \/ \E of \in {0} \cup {commit[r] : r \in 1..made} : Push(p, of)
        \/ \E r \in {Main} \cup 1..made : PromoteReads(p, r)
        \/ \E r \in 1..made : SweepReads(p, r) \/ PreviewReads(p, r)
        \/ PersonAsks(p) \/ PassReads(p) \/ RollbackReads(p)
        \/ GoesOn(p) \/ Stop(p)
    \/ QuietPush \/ Deletion \/ DeployByHand \/ DeployAgain \/ DeployPromotedAgain \/ WeekPasses
    \/ \E r \in Deployments : Build(r) \/ ServerAsks(r) \/ ServerSends(r) \/ Arrives(r) \/ DayPasses(r)
    \/ ServerDeletes

Spec == Init /\ [][Next]_vars
=============================================================================
