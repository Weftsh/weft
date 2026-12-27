---------------------------- MODULE WebhookLease ----------------------------
(***************************************************************************)
(* One delivery in the webhooks' outbox (decisions 0209 and 1288;          *)
(* crates/application/src/webhooks_deliver.rs and                          *)
(* bins/control-plane/src/hooks.rs), sent by control planes that each      *)
(* claim it under a lease.                                                 *)
(*                                                                         *)
(* Whoever claimed it waits for one of the places the loops share, reads   *)
(* its webhook, gives the place back, POSTs, and waits for a place again   *)
(* to keep how the POST ended. Nothing limits how long a wait for a place  *)
(* takes, so the lease can run out in either. A POST has a time limit.     *)
(* Control planes stop at any step, and endpoints refuse.                  *)
(*                                                                         *)
(* A trouble is an endpoint that refuses, a control plane that stops, or a *)
(* wait that outlasts what it may take. There are so many of them, and     *)
(* then no more: places come in time in the end.                           *)
(*                                                                         *)
(* Naive picks a broken control plane or store, for the must-fail configs: *)
(*   "late"    POSTs however little of its lease is left;                  *)
(*   "to-the-last" POSTs with exactly a POST's time left;                  *)
(*   "anyones" is a store that takes an end from whoever brings it;        *)
(*   "once"    is a store that hands out no claim whose lease ran out.     *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    ControlPlanes,
    LeaseTicks,
    PostTicks,      \* the longest a POST takes (WEBHOOK_POST_WITHIN)
    MaxTroubles,
    Naive           \* "none", "late", "to-the-last", "anyones" or "once"

VARIABLES
    state,      \* "waiting", "claimed" or "ended", as the store has it
    claims,     \* how many times it has been claimed, which is what tells one claim from another
    lease,      \* ticks until another may claim it
    at,         \* where each control plane is: "idle", "reads", "posts" or "ends"
    holding,    \* the claim each works on (its count), or 0
    left,       \* ticks left of the lease each was given with its claim
    posting,    \* ticks left of each one's POST
    took,       \* whether the endpoint took the POST each made
    keptBy,     \* the claim whose end the store kept last, or 0
    troubles

vars == <<state, claims, lease, at, holding, left, posting, took, keptBy, troubles>>

Init ==
    /\ state = "waiting"
    /\ claims = 0
    /\ lease = 0
    /\ at = [c \in ControlPlanes |-> "idle"]
    /\ holding = [c \in ControlPlanes |-> 0]
    /\ left = [c \in ControlPlanes |-> 0]
    /\ posting = [c \in ControlPlanes |-> 0]
    /\ took = [c \in ControlPlanes |-> FALSE]
    /\ keptBy = 0
    /\ troubles = 0

\* It lets go of the delivery and remembers nothing of it.
Forgets(c) ==
    /\ at' = [at EXCEPT ![c] = "idle"]
    /\ holding' = [holding EXCEPT ![c] = 0]
    /\ left' = [left EXCEPT ![c] = 0]
    /\ posting' = [posting EXCEPT ![c] = 0]
    /\ took' = [took EXCEPT ![c] = FALSE]

\* One that waits, or whose lease is up, is claimed in one statement.
Claim(c) ==
    /\ at[c] = "idle"
    /\ \/ state = "waiting"
       \/ state = "claimed" /\ lease = 0 /\ Naive # "once"
    /\ state' = "claimed"
    /\ claims' = claims + 1
    /\ lease' = LeaseTicks
    /\ at' = [at EXCEPT ![c] = "reads"]
    /\ holding' = [holding EXCEPT ![c] = claims + 1]
    /\ left' = [left EXCEPT ![c] = LeaseTicks]
    /\ UNCHANGED <<posting, took, keptBy, troubles>>

\* Whether a control plane with `ticks` left of its lease begins a POST.
Begins(ticks) ==
    \/ ticks > PostTicks
    \/ Naive = "to-the-last" /\ ticks = PostTicks
    \/ Naive = "late"

\* It had its place and read the webhook: it looks at the clock, and POSTs or lets go of the delivery.
Post(c) ==
    /\ at[c] = "reads"
    /\ Begins(left[c])
    /\ at' = [at EXCEPT ![c] = "posts"]
    /\ posting' = [posting EXCEPT ![c] = PostTicks]
    /\ UNCHANGED <<state, claims, lease, holding, left, took, keptBy, troubles>>

LetGo(c) ==
    /\ at[c] = "reads"
    /\ ~Begins(left[c])
    /\ Forgets(c)
    /\ UNCHANGED <<state, claims, lease, keptBy, troubles>>

\* The endpoint takes it, or refuses it or never answers.
Answered(c) ==
    /\ at[c] = "posts"
    /\ at' = [at EXCEPT ![c] = "ends"]
    /\ posting' = [posting EXCEPT ![c] = 0]
    /\ \/ took' = [took EXCEPT ![c] = TRUE] /\ UNCHANGED troubles
       \/ troubles < MaxTroubles /\ troubles' = troubles + 1 /\ UNCHANGED took
    /\ UNCHANGED <<state, claims, lease, holding, left, keptBy>>

\* It had its place again: the store keeps the end of the claim it holds, and tells any other that it did not.
Keep(c) ==
    /\ at[c] = "ends"
    /\ IF holding[c] = claims \/ Naive = "anyones"
       THEN /\ state' = IF took[c] THEN "ended" ELSE "waiting"
            /\ lease' = 0
            /\ keptBy' = holding[c]
       ELSE UNCHANGED <<state, lease, keptBy>>
    /\ Forgets(c)
    /\ UNCHANGED <<claims, troubles>>

Stop(c) ==
    /\ at[c] # "idle"
    /\ troubles < MaxTroubles
    /\ troubles' = troubles + 1
    /\ Forgets(c)
    /\ UNCHANGED <<state, claims, lease, keptBy>>

Less(ticks) == IF ticks > 0 THEN ticks - 1 ELSE 0

\* Who has waited for a place for as long as it may once this tick is over.
TooLong == {c \in ControlPlanes :
    \/ at[c] = "reads" /\ left[c] = PostTicks + 1
    \/ at[c] = "ends" /\ left[c] = 1}

\* Time passes for all alike, and past no POST's limit.
Tick ==
    /\ lease > 0 \/ \E c \in ControlPlanes : left[c] > 0 \/ posting[c] > 0
    /\ \A c \in ControlPlanes : at[c] = "posts" => posting[c] > 0
    /\ troubles + Cardinality(TooLong) <= MaxTroubles
    /\ troubles' = troubles + Cardinality(TooLong)
    /\ lease' = Less(lease)
    /\ left' = [c \in ControlPlanes |-> Less(left[c])]
    /\ posting' = [c \in ControlPlanes |-> Less(posting[c])]
    /\ UNCHANGED <<state, claims, at, holding, took, keptBy>>

Rest == state = "ended" /\ (\A c \in ControlPlanes : at[c] = "idle") /\ UNCHANGED vars

Next ==
    \/ \E c \in ControlPlanes :
        Claim(c) \/ Post(c) \/ LetGo(c) \/ Answered(c) \/ Keep(c) \/ Stop(c)
    \/ Tick \/ Rest

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ WF_vars(Tick)
    /\ WF_vars(\E c \in ControlPlanes : Claim(c))
    /\ \A c \in ControlPlanes : WF_vars(Post(c) \/ LetGo(c)) /\ WF_vars(Answered(c)) /\ WF_vars(Keep(c))

-----------------------------------------------------------------------------
TypeOK ==
    /\ state \in {"waiting", "claimed", "ended"}
    /\ claims \in 0..(2 * MaxTroubles + 1)
    /\ lease \in 0..LeaseTicks
    /\ keptBy \in 0..claims
    /\ troubles \in 0..MaxTroubles
    /\ \A c \in ControlPlanes :
        /\ at[c] \in {"idle", "reads", "posts", "ends"}
        /\ holding[c] \in 0..claims
        /\ left[c] \in 0..LeaseTicks
        /\ posting[c] \in 0..PostTicks
        /\ took[c] \in BOOLEAN

\* No two control planes POST one delivery at once.
OnePostAtOnce == Cardinality({c \in ControlPlanes : at[c] = "posts"}) <= 1

\* An end is kept only by whoever holds the claim.
OnlyTheHolderKeeps == [][keptBy' # keptBy => keptBy' = claims]_vars

\* An endpoint that takes it in the end has it, and nobody sends it again.
EveryDeliveryEnds == <>[](state = "ended")
=============================================================================
