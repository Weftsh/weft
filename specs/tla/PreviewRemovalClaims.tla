------------------------ MODULE PreviewRemovalClaims ------------------------
(* What `PreviewRemoval` must never do, and what it must do in the end. *)
EXTENDS PreviewRemoval

\* What each part needs to come to an end: builds end, time passes, what is on its way arrives, and a control plane goes
\* on with what it does or stops. A pass that keeps finding work gets through it, however often a control plane is busy
\* or stops before.
Goes == \A p \in Planes : WF_vars(GoesOn(p) \/ Stop(p))

GitHubSpec ==
    /\ Spec /\ Goes
    /\ \A r \in Deployments : WF_vars(Build(r))
    /\ WF_vars(WeekPasses)
    /\ SF_vars(\E p \in Planes : PassReads(p)) /\ SF_vars(\E p \in Planes : PassRemoves(p))

BucketSpec ==
    /\ Spec /\ Goes
    /\ WF_vars(ServerDeletes)
    /\ \A r \in Deployments :
        /\ WF_vars(ServerAsks(r)) /\ WF_vars(Arrives(r)) /\ WF_vars(DayPasses(r))
        /\ SF_vars(\E p \in Planes : SweepReads(p, r))
        /\ SF_vars(\E p \in Planes : job[p].of = r /\ SweepClears(p))
        /\ SF_vars(\E p \in Planes : job[p].of = r /\ SweepNotes(p))

-----------------------------------------------------------------------------
TypeOK ==
    /\ made \in 0..Most
    /\ status \in [Deployments -> {"none", "building", "ready", "failed"}]
    /\ commit \in [Deployments -> 0..Most]
    /\ byhand \in [Deployments -> BOOLEAN]
    /\ removed \in [Deployments -> BOOLEAN]
    /\ server \in [Deployments -> {"none", "there", "deleted"}]
    /\ archive \in [Deployments -> {"none", "sending", "there", "deleted"}]
    /\ swept \in [Deployments -> {"no", "once", "day", "done"}]
    /\ current \in {None, Main} \cup Deployments
    /\ Len(previous) <= Keep
    /\ waits \in 0..Most /\ due \in BOOLEAN
    /\ told \in 0..Most
    /\ word \in {"none", "pushed", "quiet", "deleted"}
    /\ stands \in 0..Most /\ excused \in BOOLEAN /\ before \in 0..Most

\* A removed deployment is in no routing table at its branch's address, and the branch does not fall back to an older
\* one: whatever is older than a removed deployment is removed too.
RemovedIsNotRouted ==
    /\ Address # None => ~removed[Address]
    /\ \A r \in Deployments : removed[r] => \A older \in 1..r : removed[older]

\* The build of what production serves or can be rolled back to is deleted nowhere.
ProductionKeepsItsBuilds ==
    \A r \in Retained \ {None, Main} : status[r] = "ready" /\ server[r] = "there" /\ archive[r] # "deleted"

\* Gone is for good: production is never pointed at a deployment that is gone.
GoneForGood == [][\A r \in Deployments : Gone(r) => Gone(r)']_vars

\* A removal takes only what was there as it was asked for: a person's, up to the newest their request read; a deleted
\* branch's, up to the newest there was then, and nothing once the branch was pushed since.
TakesOnlyWhatWasThere ==
    [][\A r \in Deployments : (~removed[r] /\ removed'[r]) =>
        \/ \E p \in Planes : job[p].does = "remove" /\ r <= job[p].of
        \/ word = "deleted" /\ waits # 0 /\ due /\ r <= waits]_vars

\* A preview of a deleted branch: one it had by then, or one nobody asked for since.
LeftBehind == \E r \in Named : r <= before \/ ~byhand[r]

\* A branch that is deleted and not pushed again has no preview in the end.
DeletedGoes == (word = "deleted") ~> (word # "deleted" \/ ~LeftBehind)

\* A branch whose last word is a push that builds, and whose preview no person removed since, has one in the end.
PushedStays ==
    \A r \in Deployments :
        (word = "pushed" /\ stands = r) ~> (Address # None \/ status[r] = "failed" \/ excused \/ stands # r)

\* A deployment that is gone has its build on no server and not in the bucket in the end, also when it came late.
GoneIsCleared ==
    \A r \in Deployments : Gone(r) ~> (server[r] # "there" /\ archive[r] \notin {"sending", "there"})
=============================================================================
