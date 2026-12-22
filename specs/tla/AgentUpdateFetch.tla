-------------------------- MODULE AgentUpdateFetch --------------------------
(***************************************************************************)
(* `AgentUpdate` where the releases' host may be out of some servers'      *)
(* reach (crates/domain/src/rollout_unfetched.rs): down for a while, or    *)
(* never reached from there. Such a server is told to take the release,    *)
(* cannot, and says so in its next claim. That says nothing of the         *)
(* release: the server counts as one that has not taken it, with why, and  *)
(* asks again by itself, later each time. Until it does it is one that     *)
(* never asks, which no stage waits for (in the code, an hour at most).    *)
(*                                                                         *)
(* BlamesFetch = TRUE: a server that could not fetch the release is        *)
(* unhealthy, as one that could not run it is (the previous version).      *)
(***************************************************************************)
EXTENDS AgentUpdate

CONSTANTS
    MayNotFetch,    \* the servers whose way to the releases' host may be cut, for a while or for good
    BlamesFetch

VARIABLES
    host,       \* the way to the releases' host is cut: "never" yet, "now", or it "was"
    unsaid,     \* the servers that could not fetch the release and have not said so yet
    waits       \* those that said so, and wait before they ask again

fetching == <<host, unsaid, waits>>
fetchVars == <<vars, fetching>>

FetchInit == Init /\ host = "never" /\ unsaid = {} /\ waits = {}

Cut ==
    /\ host = "never"
    /\ host' = "now"
    /\ UNCHANGED <<vars, unsaid, waits>>

Mend ==
    /\ host = "now"
    /\ host' = "was"
    /\ UNCHANGED <<vars, unsaid, waits>>

CannotFetch(a) == a \in MayNotFetch /\ host = "now"

\* a is told to take the release and cannot get at it: it stays as it is.
FailToFetch(a) ==
    /\ CannotFetch(a)
    /\ ~gone[a]
    /\ inbox[a] = "take"
    /\ inbox' = [inbox EXCEPT ![a] = "none"]
    /\ unsaid' = unsaid \cup {a}
    /\ UNCHANGED <<chosen, rec, snap, version, previous, gone, killed, absence, host, waits>>

\* a says so in its next claim: it has not taken the release, whatever the record said, and does not ask for now.
SayUnfetched(c, a) ==
    LET s == snap[c]
        untaken == [s EXCEPT !.taken = @ \ {a}, !.late = @ \ {a}, !.health[a] = "none"]
    IN
    /\ InReach
    /\ ~gone[a]
    /\ a \in unsaid
    /\ a \in s.taken
    /\ s.health[a] = "pending"
    /\ inbox[a] = "none"
    /\ Write(c, IF BlamesFetch THEN Unhealthy(s, a) ELSE untaken)
    /\ unsaid' = unsaid \ {a}
    /\ waits' = IF BlamesFetch THEN waits ELSE waits \cup {a}
    /\ idle' = IF BlamesFetch THEN idle ELSE idle \cup {a}
    /\ UNCHANGED <<fails, version, previous, inbox, gone, killed, absence, host>>

\* a asks again. While its way is still cut, nothing comes of that but the same word again.
AskAgain(a) ==
    /\ a \in waits
    /\ ~CannotFetch(a)
    /\ waits' = waits \ {a}
    /\ idle' = idle \ {a}
    /\ UNCHANGED <<fails, rec, snap, version, previous, inbox, gone, killed, absence, host, unsaid>>

\* What `AgentUpdate` does, with no release taken by a server that cannot fetch it.
Base(step) == step /\ UNCHANGED fetching
FetchWork ==
    \/ Base(\E c \in Planes : Read(c) \/ Advance(c))
    \/ Base(\E c \in Planes, a \in Agents : Offer(c, a) \/ Report(c, a) \/ TimeOut(c, a))
    \/ Base(\E a \in Agents : TellBack(a) \/ GoBack(a) \/ Fail(a) \/ (~CannotFetch(a) /\ Take(a)))
    \/ \E a \in Agents : FailToFetch(a) \/ AskAgain(a)
    \/ \E c \in Planes, a \in Agents : SayUnfetched(c, a)

FetchNext ==
    \/ FetchWork
    \/ Base(\E c \in Planes : Kill(c))
    \/ Base(\E a \in Agents : Vanish(a) \/ Arrive(a))
    \/ Cut \/ Mend
    \/ Base(Rest)

\* The way to the host may never be mended.
FetchSpec == FetchInit /\ [][FetchNext]_fetchVars /\ WF_fetchVars(FetchWork)

-----------------------------------------------------------------------------
FetchTypeOK ==
    /\ TypeOK
    /\ host \in {"never", "now", "was"}
    /\ unsaid \in SUBSET MayNotFetch
    /\ waits \in SUBSET MayNotFetch

\* A release that runs everywhere is never held against anyone's servers because some could not fetch it.
FetchIsNobodysFault == AwayIsNobodysFault

\* No stage is passed before every server it reached has taken the release, but for one that could not fetch it, which
\* is reached again as it asks again.
NoStageSkippedUnsaid ==
    \A a \in Agents \ MayNotFetch : (Cohort[a] < rec.stage /\ a \in Counted(rec)) => a \in rec.taken

\* Once halted, the rollout stays halted, no stage advances, and no server takes the release.
HaltStopsEverythingFetched ==
    [][rec.halted => (rec'.halted /\ rec'.stage = rec.stage /\ rec'.taken \subseteq rec.taken)]_fetchVars

\* The release reaches every server it runs on that asks for work and can fetch it, one that once could not included.
ReachesAllThatCanFetch ==
    <>[](\/ rec.halted
         \/ \A a \in Agents :
               gone[a] \/ CannotFetch(a) \/ a \in fails \/ version[a] = "new" \/ Team[a] \in HeldBack(rec))
=============================================================================
