-------------------------- MODULE AgentUpdateFetch --------------------------
(***************************************************************************)
(* `AgentUpdate` where the releases' host may be out of some servers'      *)
(* reach (crates/domain/src/rollout_unfetched.rs): down for a while, or    *)
(* never reached from there. Such a server is told to take the release,    *)
(* cannot, and says so in its next claim. That says nothing of the         *)
(* release: the server counts as one that has not taken it, with why, and  *)
(* asks again by itself, whether or not the host is back by then, for as   *)
(* long as it likes. It is told to take the release once more each time,   *)
(* and nobody waits for what comes of that: it counts again once it says   *)
(* that it runs the release, or that it could not. (In the code others     *)
(* stand in for it after an hour, and its team's servers are not waited    *)
(* for as they try the release, those that try it first included.)         *)
(*                                                                         *)
(* BlamesFetch = TRUE: a server that could not fetch the release is        *)
(* unhealthy, as one that could not run it is (the previous version).      *)
(* WaitsAgain = TRUE: a server told once more is waited for as if it had   *)
(* never been told before (the version after that).                        *)
(***************************************************************************)
EXTENDS AgentUpdate

CONSTANTS
    MayNotFetch,    \* the servers whose way to the releases' host may be cut, for a while or for good
    BlamesFetch,
    WaitsAgain

VARIABLES
    host,       \* the way to the releases' host is cut: "never" yet, "now", or it "was"
    unsaid,     \* the servers that could not fetch the release and have not said so yet
    waits,      \* those that said so, and wait before they ask again
    trying      \* those told to take it once more, which have not said how that went

fetching == <<host, unsaid, waits, trying>>
fetchVars == <<vars, fetching>>

FetchInit == Init /\ host = "never" /\ unsaid = {} /\ waits = {} /\ trying = {}

Cut ==
    /\ host = "never"
    /\ host' = "now"
    /\ UNCHANGED <<vars, unsaid, waits, trying>>

Mend ==
    /\ host = "now"
    /\ host' = "was"
    /\ UNCHANGED <<vars, unsaid, waits, trying>>

CannotFetch(a) == a \in MayNotFetch /\ host = "now"

\* a is told to take the release and cannot get at it: it stays as it is.
FailToFetch(a) ==
    /\ CannotFetch(a)
    /\ ~gone[a]
    /\ inbox[a] = "take"
    /\ inbox' = [inbox EXCEPT ![a] = "none"]
    /\ unsaid' = unsaid \cup {a}
    /\ UNCHANGED <<chosen, rec, snap, version, previous, gone, killed, absence, host, waits, trying>>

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
    /\ UNCHANGED <<fails, version, previous, inbox, gone, killed, absence, host, trying>>

\* a asks again, its way cut or not, and is told to take the release once more. No stage waits for it (`idle`).
TellAgain(c, a) ==
    LET s == snap[c]
        \* As in `Offer`: the rollout may have finished before a asked.
        quiet == s.stage = 3 /\ \A b \in s.taken : s.health[b] # "pending"
    IN
    /\ ~WaitsAgain
    /\ InReach
    /\ ~gone[a]
    /\ a \in waits
    /\ ~s.halted
    /\ Team[a] \notin HeldBack(s)
    /\ inbox[a] = "none"
    /\ \E finished \in {s.finished, s.finished \/ quiet} : Write(c, [s EXCEPT !.finished = finished])
    /\ inbox' = [inbox EXCEPT ![a] = "take"]
    /\ waits' = waits \ {a}
    /\ trying' = trying \cup {a}
    /\ UNCHANGED <<chosen, version, previous, gone, killed, absence, host, unsaid>>

\* a says once more that it could not: the record stays as it is.
SayAgain(c, a) ==
    /\ InReach
    /\ ~gone[a]
    /\ a \in unsaid \cap trying
    /\ inbox[a] = "none"
    /\ Write(c, snap[c])
    /\ unsaid' = unsaid \ {a}
    /\ waits' = waits \cup {a}
    /\ trying' = trying \ {a}
    /\ UNCHANGED <<chosen, version, previous, inbox, gone, killed, absence, host>>

\* a got the release this time, and says whether it runs, or has not called in for ten minutes: it has taken it. One
\* that was trying it as the rollout finished fails alone, as one that took it after that does.
Judged(c, a) ==
    LET s == snap[c]
        took == [s EXCEPT !.taken = @ \cup {a}, !.late = IF s.finished THEN @ \cup {a} ELSE @]
        healthy == ~gone[a] /\ version[a] = "new" /\ a \notin fails
    IN
    /\ InReach
    /\ a \in trying
    /\ gone[a] \/ (inbox[a] = "none" /\ a \notin unsaid /\ previous[a] = "old")
    /\ Write(c, IF healthy THEN [took EXCEPT !.health[a] = "healthy"] ELSE Unhealthy(took, a))
    /\ trying' = trying \ {a}
    /\ idle' = idle \ {a}
    /\ UNCHANGED <<fails, version, previous, inbox, gone, killed, absence, host, unsaid, waits>>

\* a asks again, and is one no stage has reached yet: `Offer` tells it, and the stage waits for it.
AskAsNew(a) ==
    /\ WaitsAgain
    /\ a \in waits
    /\ waits' = waits \ {a}
    /\ idle' = idle \ {a}
    /\ UNCHANGED <<fails, rec, snap, version, previous, inbox, gone, killed, absence, host, unsaid, trying>>

\* What `AgentUpdate` does, with no release taken by a server that cannot fetch it.
Base(step) == step /\ UNCHANGED fetching
FetchWork ==
    \/ Base(\E c \in Planes : Read(c) \/ Advance(c))
    \/ Base(\E c \in Planes, a \in Agents : Offer(c, a) \/ Report(c, a) \/ TimeOut(c, a))
    \/ Base(\E a \in Agents : TellBack(a) \/ GoBack(a) \/ Fail(a) \/ (~CannotFetch(a) /\ Take(a)))
    \/ \E a \in Agents \ trying : FailToFetch(a)
    \/ \E c \in Planes, a \in Agents : SayUnfetched(c, a)

\* What comes of a's asking again, which may be for ever.
Retry(a) ==
    \/ a \in trying /\ FailToFetch(a)
    \/ \E c \in Planes : TellAgain(c, a) \/ SayAgain(c, a) \/ Judged(c, a)
    \/ AskAsNew(a)

FetchNext ==
    \/ FetchWork
    \/ \E a \in MayNotFetch : Retry(a)
    \/ Base(\E c \in Planes : Kill(c))
    \/ Base(\E a \in Agents : Vanish(a) \/ Arrive(a))
    \/ Cut \/ Mend
    \/ Base(Rest)

\* The way to the host may never be mended. However often one server asks again, the control planes and the other
\* servers get on with their own work, and no more than that is assumed of them.
FetchSpec ==
    FetchInit /\ [][FetchNext]_fetchVars /\ WF_fetchVars(FetchWork) /\ \A a \in MayNotFetch : WF_fetchVars(Retry(a))

-----------------------------------------------------------------------------
FetchTypeOK ==
    /\ TypeOK
    /\ host \in {"never", "now", "was"}
    /\ unsaid \in SUBSET MayNotFetch
    /\ waits \in SUBSET MayNotFetch
    /\ trying \in SUBSET (MayNotFetch \ waits)

\* A release that runs everywhere is never held against anyone's servers because some could not fetch it.
FetchIsNobodysFault == AwayIsNobodysFault

\* No stage is passed before every server it reached has taken the release, but for one that could not fetch it.
NoStageSkippedUnsaid ==
    \A a \in Agents \ MayNotFetch : (Cohort[a] < rec.stage /\ a \in Counted(rec)) => a \in rec.taken

\* Once halted, the rollout stays halted, no stage advances, and no server is told to take the release: one that was
\* told before may yet say how that went.
HaltStopsEverythingFetched ==
    [][rec.halted => /\ rec'.halted
                     /\ rec'.stage = rec.stage
                     /\ rec'.taken \subseteq rec.taken \cup trying
                     /\ \A a \in Agents : inbox'[a] = "take" => inbox[a] = "take"]_fetchVars

\* The release reaches every server it runs on that asks for work and can fetch it, one that once could not included,
\* however often and for however long another that cannot asks for it again.
ReachesAllThatCanFetch ==
    <>[](\/ rec.halted
         \/ \A a \in Agents :
               gone[a] \/ CannotFetch(a) \/ a \in fails \/ version[a] = "new" \/ Team[a] \in HeldBack(rec))
=============================================================================
