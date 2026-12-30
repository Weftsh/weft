------------------------------ MODULE PushPaths ------------------------------
(***************************************************************************)
(* When a push may be kept as skipped, because nothing on its project's    *)
(* deploy paths changed. PushPaths.md says what each part stands for.      *)
(*                                                                         *)
(* One branch of one project, a preview's or the production branch, whose  *)
(* list names one of two files. A push in hand reads the branch's          *)
(* deployments and what it serves, asks GitHub what changed since, and     *)
(* writes: three steps, beside another push, builds that end, and people.  *)
(*                                                                         *)
(* Flaw is "none", or the one thing done wrong:                            *)
(* "last-push": the pushed commit is compared with the push before it.     *)
(* "ready-only": a deployment that is still building is passed over.       *)
(* "read-once": the skip is written without looking again.                 *)
(* "newest-ready": the commit is compared with the branch's newest ready   *)
(*   deployment, also where production serves another.                     *)
(* "newest-only": the last look is at the newest deployment alone, not at  *)
(*   what the branch serves.                                               *)
(* "not-yet-live": one that is ready, and that production is still to move *)
(*   to, is passed over.                                                   *)
(* "promoted-not-counted": production's build of a promoted preview is     *)
(*   passed over, as one of another branch.                                *)
(* "never-skips": a push deploys, whatever GitHub said.                    *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    Commits,    \* how many commits there may be, with the one the branch starts from
    Most,       \* how many deployments
    Pushes,     \* how many pushes are in hand at once
    Kinds,      \* the branches looked at: "production", "preview"
    Flaw

VARIABLES
    kind,       \* whether it is the production branch, or a preview's
    commits,    \* each: what the listed file holds, and the commits it is made on; first, where it left production
    made,       \* its deployments, oldest first: of which commit (0: none, see `DeployByHand`), and how they stand
    current,    \* the deployment production serves, 0 before the first
    pinned,     \* a person rolled production back: it moves to nothing by itself
    passed,     \* the deployments a person passed over as they promoted an older one
    job,        \* each push in hand: what it does next, its commit, what it read (`Reads`), what GitHub said (`Asks`)
    word        \* the last push Weft wrote down, until a person deploys something else or removes what it stands on

vars == <<kind, commits, made, current, pinned, passed, job, word>>
people == <<current, pinned, passed>>

Fork == 1
\* What the other file holds is asked by nobody, so no commit says it.
Files == {"listed", "other"}
Deployments == 1..Len(made)
Idle == [does |-> "nothing", of |-> 0, newest |-> 0, serves |-> 0, since |-> 0, said |-> "nothing"]
NoWord == [did |-> "nothing", of |-> 0, by |-> 0]

\* A removed deployment answers nowhere again, however its build ends (PreviewRemoval.tla): nothing more is kept of it.
Removed == [of |-> 0, status |-> "removed"]

Max(set) == IF set = {} THEN 0 ELSE CHOOSE m \in set : \A n \in set : n <= m

Live == {r \in Deployments : made[r] # Removed}
Newest == Max(Live)

\* The deployments a push looks at: all of them. On the production branch one of no commit may be production's build of
\* a promoted preview, which bears the preview's branch.
Seen == IF Flaw = "promoted-not-counted" THEN {r \in Live : made[r].of # 0} ELSE Live
Building == {r \in Live : made[r].status = "building"}
Ready == {r \in Live : made[r].status = "ready"}

\* The deployment the branch's address answers with: production's own choice, or a preview's newest ready one.
Serves == IF kind = "production" THEN current ELSE Max(Ready)

\* Ready, and production is still to move to it by itself (`going_live`, GoingLive.tla).
Going == {r \in Ready : kind = "production" /\ ~pinned /\ r > current /\ r \notin passed}

\* The commit of deployment `r`. A preview that serves nothing is as where it left the production branch; production is
\* as nothing at all.
CommitOf(r) == IF r # 0 THEN made[r].of ELSE IF kind = "production" THEN 0 ELSE Fork

\* Whether the listed file is the same in two commits. Of a folder, and of nothing, nobody can say so.
Alike(a, b) == a # 0 /\ b # 0 /\ commits[a].listed = commits[b].listed

Init ==
    /\ kind \in Kinds
    /\ commits = <<[listed |-> 0, past |-> {}]>>
    /\ made = <<>>
    /\ current = 0 /\ pinned = FALSE /\ passed = {}
    /\ job = [p \in 1..Pushes |-> Idle]
    /\ word = NoWord

-----------------------------------------------------------------------------
\* A push.

\* A push takes the first free place: which one it has makes no difference.
Free(p) == job[p] = Idle /\ \A q \in 1..(p - 1) : job[q] # Idle

\* There is room for the deployment of each push in hand.
Room == Len(made) + Cardinality({p \in 1..Pushes : job[p] # Idle}) < Most

Goes(p, commit, does) == job' = [job EXCEPT ![p] = [Idle EXCEPT !.does = does, !.of = commit]]

Keep(status, commit) == made' = Append(made, [of |-> commit, status |-> status])

\* The branch's newest deployment is of this commit and did not fail: it answers the push (`deploy_push`).
Answered(commit) == Newest # 0 /\ made[Newest].of = commit /\ made[Newest].status # "failed"

\* The first step: a control plane that was told of a push reads the newest deployment and the one the branch serves,
\* and keeps the commit of that one to ask about.
Reads(p, commit) ==
    LET since == CASE Flaw = "last-push" -> Max(commits'[commit].past \cup {Fork})
                   [] Flaw = "newest-ready" -> CommitOf(Max(Ready))
                   [] OTHER -> CommitOf(Serves)
        waits == Seen \cap ((IF Flaw = "ready-only" THEN {} ELSE Building)
                            \cup (IF Flaw = "not-yet-live" THEN {} ELSE Going)) IN
    /\ Free(p)
    /\ Room
    /\ ~Answered(commit)
    /\ IF waits # {} \/ since = 0 THEN Goes(p, commit, "deploy")
       ELSE job' = [job EXCEPT ![p] =
                [Idle EXCEPT !.does = "ask", !.of = commit, !.newest = Max(Seen), !.serves = Serves, !.since = since]]
    /\ UNCHANGED <<kind, made, people, word>>

\* A new commit that changes some files, made on any there is: made on an older one, it is a force push, which may take
\* a change back.
Push(p, on, changes) ==
    /\ Len(commits) < Commits
    /\ commits' = Append(commits,
        [listed |-> IF "listed" \in changes THEN 1 - commits[on].listed ELSE commits[on].listed,
         past |-> commits[on].past \cup {on}])
    /\ Reads(p, Len(commits) + 1)

\* A commit there was before: a force push back to it, or a push told twice.
PushAgain(p, commit) == UNCHANGED commits /\ Reads(p, commit)

With(commit) == commits[commit].past \cup {commit}

\* What GitHub may say changed in the listed file since the commit asked about: it compares with the newest commit both
\* are made on. That is the one asked about only if it is in the pushed one's history: if it is not, or GitHub does not
\* answer, which may be at any time, nobody can tell.
Says(since, commit) ==
    {"cannot tell"} \cup
        IF Max(With(since) \cap With(commit)) # since THEN {}
        ELSE IF Alike(since, commit) THEN {"unchanged"} ELSE {"changed"}

\* The second: the push asks GitHub, keeps the answer, and goes on to skip only when nothing changed.
Asks(p) ==
    /\ job[p].does = "ask"
    /\ \E said \in Says(job[p].since, job[p].of) :
        job' = IF said = "unchanged" /\ Flaw # "never-skips"
               THEN [job EXCEPT ![p].does = "skip", ![p].said = said]
               ELSE [job EXCEPT ![p] = [Idle EXCEPT !.does = "deploy", !.of = job[p].of, !.said = said]]
    /\ UNCHANGED <<kind, commits, made, people, word>>

\* The third: one step looks whether all is as it was read, and writes the skip. If not, the push deploys.
Skips(p) ==
    LET same == Max(Seen) = job[p].newest /\ (Flaw = "newest-only" \/ Serves = job[p].serves) IN
    /\ job[p].does = "skip"
    /\ IF same \/ Flaw = "read-once"
       THEN /\ Keep("skipped", job[p].of)
            /\ word' = [did |-> "skipped", of |-> job[p].of, by |-> Serves]
            /\ job' = [job EXCEPT ![p] = Idle]
       ELSE Goes(p, job[p].of, "deploy") /\ UNCHANGED <<made, word>>
    /\ UNCHANGED <<kind, commits, people>>

Deploys(p) ==
    /\ job[p].does = "deploy"
    /\ IF Answered(job[p].of) THEN UNCHANGED <<made, word>>
       ELSE /\ Keep("building", job[p].of)
            /\ word' = [did |-> "deployed", of |-> job[p].of, by |-> Len(made) + 1]
    /\ job' = [job EXCEPT ![p] = Idle]
    /\ UNCHANGED <<kind, commits, people>>

-----------------------------------------------------------------------------
\* Builds, and people.

BuildEnds(r) ==
    /\ made[r].status = "building"
    /\ \E status \in {"ready", "failed"} : made' = [made EXCEPT ![r].status = status]
    /\ UNCHANGED <<kind, commits, people, job, word>>

GoesLive(r) ==
    /\ r \in Going
    /\ current' = r
    /\ UNCHANGED <<kind, commits, made, pinned, passed, job, word>>

\* Of a commit there is, or of none (0): from a folder, or production's build of another branch's preview.
DeployByHand(commit) ==
    /\ Room
    /\ Keep("building", commit)
    /\ word' = NoWord
    /\ UNCHANGED <<kind, commits, people, job>>

\* A person promotes a ready deployment, or rolls production back (`promote` and `rollback_to` in alias.rs): here to any
\* ready one, which is more than it allows.
PersonMoves(r, back) ==
    /\ kind = "production" /\ r \in Ready \ {current} /\ (back => current # 0)
    /\ current' = r
    /\ pinned' = back
    /\ passed' = IF back THEN passed ELSE {n \in Ready : n > r}
    /\ word' = NoWord
    /\ UNCHANGED <<kind, commits, made, job>>

\* A person removes the preview: the request read the newest deployment, and removes all up to that one. It may have
\* read long ago, so that is any deployment there is: each was the newest once.
PersonRemoves(read) ==
    /\ kind = "preview" /\ made[read] # Removed
    /\ made' = [r \in Deployments |-> IF r <= read THEN Removed ELSE made[r]]
    /\ word' = IF word.by \in 1..read THEN NoWord ELSE word
    /\ UNCHANGED <<kind, commits, people, job>>

Next ==
    \/ \E p \in 1..Pushes :
        \/ \E on \in 1..Len(commits) : PushAgain(p, on) \/ \E changes \in SUBSET Files \ {{}} : Push(p, on, changes)
        \/ Asks(p) \/ Skips(p) \/ Deploys(p)
    \/ \E r \in Deployments :
        BuildEnds(r) \/ GoesLive(r) \/ PersonRemoves(r) \/ \E back \in BOOLEAN : PersonMoves(r, back)
    \/ \E commit \in 0..Len(commits) : DeployByHand(commit)

\* Builds end, and production moves. A push need not go on: one whose control plane stopped never takes its next step.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(\E r \in Deployments : BuildEnds(r) \/ GoesLive(r))

-----------------------------------------------------------------------------
TypeOK ==
    /\ kind \in {"production", "preview"}
    /\ Len(commits) \in 1..Commits
    /\ \A c \in 1..Len(commits) : commits[c].listed \in 0..1 /\ commits[c].past \subseteq 1..(c - 1)
    /\ Len(made) <= Most
    /\ \A r \in Deployments :
        made[r] \in [of: 0..Len(commits), status: {"building", "ready", "failed", "skipped", "removed"}]
    /\ current \in 0..Len(made) /\ pinned \in BOOLEAN /\ passed \subseteq Deployments
    /\ job \in [1..Pushes -> [does: {"nothing", "ask", "skip", "deploy"}, of: 0..Len(commits),
                           newest: 0..Len(made), serves: 0..Len(made), since: 0..Len(commits),
                           said: {"nothing", "unchanged", "changed", "cannot tell"}]]
    /\ word.did \in {"nothing", "skipped", "deployed"} /\ word.of \in 0..Len(commits) /\ word.by \in 0..Len(made)

\* What the branch serves, and what a build under way or a ready one will make it serve by itself.
Stands ==
    {CommitOf(Serves)} \cup {made[r].of : r \in Going \cup {b \in Building : b > Serves /\ ~pinned}}

\* No push is written down as skipped while what the branch serves, or a build under way will make it serve, differs
\* from the pushed commit in the listed file. It holds from the write on, for as long as that push is the last word.
SkippedIsServed ==
    word.did = "skipped" =>
        /\ kind = "production" => current # 0
        /\ \A commit \in Stands : Alike(commit, word.of)

\* Once pushes stop and builds end, the branch serves the listed file as its last push has it, unless that push's build
\* failed, or a person deployed something else, removed the preview, or holds production where they rolled it back to.
ServesTheLastPush ==
    <>[](\/ word.did = "nothing" \/ pinned
         \/ word.did = "deployed" /\ made[word.by].status = "failed"
         \/ Alike(CommitOf(Serves), word.of))

\* A push deploys without asking GitHub only when a build or a promotion is under way or nobody can say what is served,
\* on GitHub's answer only when that is not "unchanged", and after that answer only when somebody came between.
DeploysForAReason ==
    [][\A p \in 1..Pushes : job'[p].does = "deploy" =>
        /\ job[p] = Idle => Building \cup Going # {} \/ CommitOf(Serves) = 0
        /\ job[p].does = "ask" => job'[p].said \in {"changed", "cannot tell"}
        /\ job[p].does = "skip" => Newest # job[p].newest \/ Serves # job[p].serves]_vars

\* No push is dropped: as Weft is done with one, the branch's newest deployment is of its commit. Told twice, it adds
\* none.
EachPushIsKeptOnce ==
    [][\A p \in 1..Pushes : job[p] # Idle /\ job'[p] = Idle =>
        /\ Newest' # 0 /\ made'[Newest'].of = job[p].of
        /\ made' # made => ~Answered(job[p].of)]_vars
=============================================================================
