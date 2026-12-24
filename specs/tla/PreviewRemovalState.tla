------------------------ MODULE PreviewRemovalState ------------------------
(* What `PreviewRemoval` keeps track of, and what it reads from that. *)
EXTENDS Integers, Sequences, FiniteSets

CONSTANTS
    Most,       \* the most deployments the branch ever has
    Planes,     \* the control planes
    Keep,       \* earlier revisions the alias keeps for rollback
    Parts,      \* what happens beside a person deploying and removing: of "github", "production", "promotes", "builds"
    Flaw

VARIABLES
    made,       \* how many deployments the branch has had: they are 1..made, in the order they were made
    status,     \* status[r]: "none" (not made yet), "building", "ready", or "failed" (or skipped)
    commit,     \* commit[r]: the first deployment that was of its commit
    byhand,     \* byhand[r]: a person asked for it, or it is one such deployed again
    from,       \* from[r]: the preview that it is production's build of (`promoted_from`), or 0 for a preview
    removed,    \* removed[r]: it was marked removed
    server,     \* server[r]: its build on the server is "none", "there" or "deleted"
    archive,    \* archive[r]: its archive in the bucket is "none", "sending", "there" or "deleted"
    swept,      \* swept[r]: the bucket's passes over it: "no", "once", "day" (one has passed since), or "done"
    current,    \* the revision production serves, or None
    previous,   \* those it served before, oldest first, at most Keep of them
    wanted,     \* the build of a preview a person last chose for production, or 0 once they chose something else
    waits,      \* the removal that waits: the newest deployment it takes, or 0
    due,        \* its 7 days are over
    job,        \* job[p]: what a control plane is doing, and of which deployment or commit
    told,       \* a deployment the server was told is gone, which it is about to delete, or 0
    word,       \* what GitHub last said of the branch: "none", "pushed", "quiet" (it builds nothing), "deleted"
    stands,     \* the deployment the last word is answered by, once a push is answered, or 0
    excused,    \* a person removed that one since
    before      \* the newest deployment there was when the branch was last said to be deleted

alias == <<current, previous, wanted>>
builds == <<server, archive, swept>>
deployments == <<made, status, commit, byhand, from>>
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

\* The deployments of the branch that are its own, and not production's builds of them.
Previews == {r \in 1..made : from[r] = 0}
Live == {r \in Previews : ~removed[r]}
\* What a routing table names at the branch's address: its newest ready preview that is not removed.
Named == {r \in Previews : status[r] = "ready" /\ (Flaw = "unfiltered" \/ ~removed[r])}
Address == IF Named = {} THEN None ELSE Max(Named)

Init ==
    /\ made = 0
    /\ status = [r \in Deployments |-> "none"]
    /\ commit = [r \in Deployments |-> 0]
    /\ byhand = [r \in Deployments |-> FALSE]
    /\ from = [r \in Deployments |-> 0]
    /\ removed = [r \in Deployments |-> FALSE]
    /\ server = [r \in Deployments |-> "none"]
    /\ archive = [r \in Deployments |-> "none"]
    /\ swept = [r \in Deployments |-> "no"]
    /\ current = None
    /\ previous = <<>>
    /\ wanted = 0
    /\ waits = 0
    /\ due = FALSE
    /\ job = [p \in Planes |-> Idle]
    /\ told = 0
    /\ word = "none"
    /\ stands = 0
    /\ excused = FALSE
    /\ before = 0
=============================================================================
