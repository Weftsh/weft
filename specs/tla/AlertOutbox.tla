---------------------------- MODULE AlertOutbox ----------------------------
(***************************************************************************)
(* One alert in the outbox (decision 0100, crates/application/src/alerts.rs)*)
(* mailed to a team's confirmed addresses by control planes, each claiming *)
(* it under a lease.                                                       *)
(*                                                                         *)
(* A claim reads which addresses are still to be mailed (confirmed, less   *)
(* those the store says were mailed) and sends to them one at a time,      *)
(* each only while its own lease has time left, telling the store after    *)
(* each that it was mailed; the store takes that, and how the claim ended, *)
(* only from the claim it holds (its count of claims). A send the relay    *)
(* refuses ends the claim to be tried again, until the alert has been      *)
(* claimed as often as it may be, when it is given up. Control planes      *)
(* crash, or stall long enough for their lease to run out with a mail sent *)
(* and not yet told to the store: the one way an address is mailed twice.  *)
(*                                                                         *)
(* Naive picks a broken control plane, for the must-fail configs:          *)
(*   "resend"  mails every confirmed address on each claim, not only those *)
(*             still to be mailed;                                         *)
(*   "overrun" sends after its own lease ran out.                          *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    ControlPlanes,
    Addresses,      \* the team's confirmed addresses
    MaxClaims,
    LeaseTicks,
    MaxStalls,      \* crashes and stalls past the lease, together
    Naive           \* "none", "resend" or "overrun"

VARIABLES
    state,      \* "waiting", "claimed" or "ended"
    how,        \* how it ended: "sent", "gave up", or "none"
    claims,     \* how many times it has been claimed
    storeLeft,  \* ticks left on the lease the store holds
    sentTo,     \* addresses the store was told were mailed
    holding,    \* each control plane's claim (its count), or 0
    myLeft,     \* ticks each control plane believes its lease has left
    todo,       \* addresses each control plane has still to mail
    pending,    \* the address each has mailed and not yet told the store of, or None
    mailed,     \* how many times each address was mailed
    stalls

vars == <<state, how, claims, storeLeft, sentTo, holding, myLeft, todo, pending, mailed, stalls>>

None == "none"
MaxMails == MaxClaims + 1

Init ==
    /\ state = "waiting"
    /\ how = None
    /\ claims = 0
    /\ storeLeft = 0
    /\ sentTo = {}
    /\ holding = [c \in ControlPlanes |-> 0]
    /\ myLeft = [c \in ControlPlanes |-> 0]
    /\ todo = [c \in ControlPlanes |-> {}]
    /\ pending = [c \in ControlPlanes |-> None]
    /\ mailed = [a \in Addresses |-> 0]
    /\ stalls = 0

\* What the store takes from `c`: only from the claim it holds.
Holds(c) == holding[c] = claims /\ state = "claimed"
Taken(c) == Holds(c)

Drop(c) ==
    /\ holding' = [holding EXCEPT ![c] = 0]
    /\ myLeft' = [myLeft EXCEPT ![c] = 0]
    /\ todo' = [todo EXCEPT ![c] = {}]
    /\ pending' = [pending EXCEPT ![c] = None]

\* A waiting alert, or one whose lease ran out, is claimed; the last claim it may have gives it up.
Claim(c) ==
    /\ holding[c] = 0
    /\ \/ state = "waiting"
       \/ state = "claimed" /\ storeLeft = 0
    /\ IF claims < MaxClaims
       THEN /\ claims' = claims + 1
            /\ state' = "claimed"
            /\ storeLeft' = LeaseTicks
            /\ holding' = [holding EXCEPT ![c] = claims + 1]
            /\ myLeft' = [myLeft EXCEPT ![c] = LeaseTicks]
            /\ todo' = [todo EXCEPT ![c] = IF Naive = "resend" THEN Addresses ELSE Addresses \ sentTo]
            /\ UNCHANGED how
       ELSE /\ state' = "ended"
            /\ how' = "gave up"
            /\ UNCHANGED <<claims, storeLeft, holding, myLeft, todo>>
    /\ UNCHANGED <<sentTo, pending, mailed, stalls>>

\* The relay takes the mail: delivered, and not yet told to the store.
Send(c, a) ==
    /\ holding[c] # 0
    /\ pending[c] = None
    /\ a \in todo[c]
    /\ myLeft[c] > 0 \/ Naive = "overrun"
    /\ mailed[a] < MaxMails
    /\ mailed' = [mailed EXCEPT ![a] = @ + 1]
    /\ pending' = [pending EXCEPT ![c] = a]
    /\ todo' = [todo EXCEPT ![c] = @ \ {a}]
    /\ UNCHANGED <<state, how, claims, storeLeft, sentTo, holding, myLeft, stalls>>

\* The store is told; a claim it no longer holds hears so and stops.
Mark(c) ==
    /\ pending[c] # None
    /\ IF Taken(c)
       THEN /\ sentTo' = sentTo \cup {pending[c]}
            /\ pending' = [pending EXCEPT ![c] = None]
            /\ UNCHANGED <<holding, myLeft, todo>>
       ELSE /\ Drop(c)
            /\ UNCHANGED sentTo
    /\ UNCHANGED <<state, how, claims, storeLeft, mailed, stalls>>

\* The relay refuses a mail: the claim ends, to be tried again.
Refused(c, a) ==
    /\ holding[c] # 0
    /\ pending[c] = None
    /\ a \in todo[c]
    /\ myLeft[c] > 0 \/ Naive = "overrun"
    /\ IF Taken(c) THEN state' = "waiting" ELSE UNCHANGED state
    /\ Drop(c)
    /\ UNCHANGED <<how, claims, storeLeft, sentTo, mailed, stalls>>

\* Every address mailed and told: the alert is sent.
Finish(c) ==
    /\ holding[c] # 0
    /\ pending[c] = None
    /\ todo[c] = {}
    /\ IF Taken(c)
       THEN /\ state' = "ended"
            /\ how' = "sent"
       ELSE UNCHANGED <<state, how>>
    /\ Drop(c)
    /\ UNCHANGED <<claims, storeLeft, sentTo, mailed, stalls>>

\* Time passes; it never runs a lease out under a mail sent and not yet told (the time limit on a send is shorter
\* than what a claim leaves itself to send in), unless the control plane stalls.
Tick ==
    /\ \E c \in ControlPlanes : myLeft[c] > 0
    /\ \A c \in ControlPlanes : myLeft[c] = 1 => pending[c] = None
    /\ myLeft' = [c \in ControlPlanes |-> IF myLeft[c] > 0 THEN myLeft[c] - 1 ELSE 0]
    /\ storeLeft' = IF storeLeft > 0 THEN storeLeft - 1 ELSE 0
    /\ UNCHANGED <<state, how, claims, sentTo, holding, todo, pending, mailed, stalls>>

\* A control plane stalls past its lease without knowing it (a pause between reading the clock and acting), or
\* crashes; a crash forgets the claim.
Stall(c) ==
    /\ stalls < MaxStalls
    /\ Holds(c)
    /\ storeLeft' = 0
    /\ stalls' = stalls + 1
    /\ UNCHANGED <<state, how, claims, sentTo, holding, myLeft, todo, pending, mailed>>

Crash(c) ==
    /\ stalls < MaxStalls
    /\ holding[c] # 0
    /\ Drop(c)
    /\ stalls' = stalls + 1
    /\ UNCHANGED <<state, how, claims, storeLeft, sentTo, mailed>>

\* A claim whose lease has run out, as its control plane reads the clock, is let go of, to be claimed again.
LetGo(c) ==
    /\ holding[c] # 0
    /\ pending[c] = None
    /\ myLeft[c] = 0
    /\ Drop(c)
    /\ UNCHANGED <<state, how, claims, storeLeft, sentTo, mailed, stalls>>

\* The lease the store holds runs out once no one holds it any longer.
Lapse ==
    /\ state = "claimed"
    /\ storeLeft > 0
    /\ \A c \in ControlPlanes : ~Holds(c)
    /\ storeLeft' = 0
    /\ UNCHANGED <<state, how, claims, sentTo, holding, myLeft, todo, pending, mailed, stalls>>

Rest == state = "ended" /\ \A c \in ControlPlanes : holding[c] = 0 /\ UNCHANGED vars

Next ==
    \/ \E c \in ControlPlanes : Claim(c) \/ Mark(c) \/ Finish(c) \/ LetGo(c) \/ Stall(c) \/ Crash(c)
    \/ \E c \in ControlPlanes, a \in Addresses : Send(c, a) \/ Refused(c, a)
    \/ Tick \/ Lapse \/ Rest

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ WF_vars(Tick)
    /\ WF_vars(Lapse)
    /\ \A c \in ControlPlanes : WF_vars(Mark(c)) /\ WF_vars(Finish(c)) /\ WF_vars(LetGo(c))
    /\ \A c \in ControlPlanes, a \in Addresses : WF_vars(Send(c, a) \/ Refused(c, a))
    /\ SF_vars(\E c \in ControlPlanes : Claim(c))

-----------------------------------------------------------------------------
TypeOK ==
    /\ state \in {"waiting", "claimed", "ended"}
    /\ how \in {"sent", "gave up", None}
    /\ claims \in 0..MaxClaims
    /\ sentTo \subseteq Addresses
    /\ \A c \in ControlPlanes : holding[c] \in 0..MaxClaims /\ todo[c] \subseteq Addresses
    /\ \A c \in ControlPlanes : pending[c] \in Addresses \cup {None}
    /\ \A a \in Addresses : mailed[a] \in 0..MaxMails

\* An address is mailed an alert once, but for a control plane that crashed or stalled past its lease with a mail
\* sent and not told.
MailedOnce == \A a \in Addresses : mailed[a] <= 1 + stalls

\* Sent only once every address was mailed.
SentMeansMailed == how = "sent" => \A a \in Addresses : mailed[a] >= 1

\* Claimed no more often than it may be.
ClaimsWithinLimit == claims <= MaxClaims

\* An ended alert stays ended, as it ended.
EndedStays == [][state = "ended" => state' = "ended" /\ how' = how]_vars

\* Every alert ends: sent, or given up.
EveryAlertEnds == <>(state = "ended")
=============================================================================
