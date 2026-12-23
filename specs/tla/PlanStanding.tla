---------------------------- MODULE PlanStanding ----------------------------
(***************************************************************************)
(* A team's plan as Stripe's webhooks report it (decision 0087; the route  *)
(* POST /v1/webhooks/stripe in bins/control-plane).                        *)
(*                                                                         *)
(* Stripe changes the team's subscription now and then (paid, past due,    *)
(* cancelled), and sends an event for each change, again and again until   *)
(* a control plane answers it 2xx, and now and then once more after that,  *)
(* so an event may arrive twice, late, or after a newer one. The           *)
(* subscription's state is modelled as how many changes it has had, so a   *)
(* newer state is a larger number, and an event is named by the state it   *)
(* carried.                                                                *)
(*                                                                         *)
(* Mode "fetch" (the design): a delivery is stored, once by its id, and    *)
(* answered 2xx; nothing is asked of Stripe and no lock is waited for      *)
(* before that. A control plane then takes a stored event, reads the       *)
(* subscription from Stripe as it is now under the team's billing lock,    *)
(* stores it as the plan, and only then notes the event as handled. Two    *)
(* control planes may have the same event at once: the lease one takes it  *)
(* with is not relied on here. One stopped at any step, or that could not  *)
(* go on (Stripe down, the lock busy, a status it does not know), drops    *)
(* the billing lock, as Postgres does with the connection, and leaves the  *)
(* event as stored: Stop is both.                                          *)
(*                                                                         *)
(* "early": answer 2xx as the delivery arrives, before it is stored.       *)
(* "dropped": take the stored event out of the store before it is handled. *)
(* "payload": store the state the event carried. "unlocked": read from     *)
(* Stripe without the lock.                                                *)
(*                                                                         *)
(* An event may also never arrive: an endpoint not sent that kind, a       *)
(* secret changed on one side, an outage longer than Stripe's retries. So  *)
(* a plane also looks with no event to answer (a person opens the plan,    *)
(* the pass finds its period over, Stripe refuses it a quantity): the same *)
(* lock, read and store. "events": no plane does, as it was until 21       *)
(* December 2026.                                                          *)
(*                                                                         *)
(* A referral's reward writes the same row (decision 0198): it reads the   *)
(* team's billing, has Stripe make the customer the credit goes to, and    *)
(* stores the row again with it, all under the lock. "award": the same     *)
(* without it, as it was until 21 December 2026.                           *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Planes,     \* control planes taking Stripe's deliveries
    MaxChange,  \* how many times Stripe changes the subscription
    MaxStop,    \* how many times a control plane may stop, or fail, part way
    MaxLost,    \* how many events never arrive
    Mode

None == "none"
Award == "award"

VARIABLES
    stripe,     \* the subscription as Stripe holds it: how many changes it has had
    answered,   \* the events Stripe has had a 2xx for
    lost,       \* the events that never arrive
    arrived,    \* "early" alone: the events answered and not stored yet
    inbox,      \* the events stored and not handled yet
    handled,    \* the events stored and handled
    pc,         \* pc[p]: "idle", "taken", "locked", "read" or "stored"
    taken,      \* taken[p]: the stored event plane p is handling, or 0 when it looks with none
    seen,       \* seen[p]: the state plane p read, or took from the event
    lock,       \* the plane holding the team's billing lock, or None
    stored,     \* the state the control plane stored
    high,       \* the newest state ever stored
    said,       \* how many lines the activity log has of the plan
    award,      \* the reward: "due", "locked", "read" or "done"
    row,        \* the stored state the reward read, and stores again with the customer
    stops

deliveries == <<answered, lost, arrived>>
events == <<inbox, handled>>
work == <<pc, taken, seen>>
plan == <<stored, high, said>>
reward == <<award, row>>
vars == <<stripe, deliveries, events, work, lock, plan, reward, stops>>

States == 0..MaxChange
Events == 1..MaxChange

TypeOK ==
    /\ stripe \in States
    /\ answered \subseteq Events
    /\ lost \subseteq Events
    /\ arrived \subseteq Events
    /\ inbox \subseteq Events
    /\ handled \subseteq Events
    /\ pc \in [Planes -> {"idle", "taken", "locked", "read", "stored"}]
    /\ taken \in [Planes -> States]
    /\ seen \in [Planes -> States]
    /\ lock \in Planes \cup {None, Award}
    /\ stored \in States
    /\ high \in States
    /\ said \in Nat
    /\ award \in {"due", "locked", "read", "done"}
    /\ row \in States
    /\ stops \in 0..MaxStop

Init ==
    /\ stripe = 0
    /\ answered = {}
    /\ lost = {}
    /\ arrived = {}
    /\ inbox = {}
    /\ handled = {}
    /\ pc = [p \in Planes |-> "idle"]
    /\ taken = [p \in Planes |-> 0]
    /\ seen = [p \in Planes |-> 0]
    /\ lock = None
    /\ stored = 0
    /\ high = 0
    /\ said = 0
    /\ award = "due"
    /\ row = 0
    /\ stops = 0

\* The subscription changes in Stripe, which has an event of its new state to send from then on.
Change ==
    /\ stripe < MaxChange
    /\ stripe' = stripe + 1
    /\ UNCHANGED <<deliveries, events, work, lock, plan, reward, stops>>

\* An event never arrives.
Lose(e) ==
    /\ Cardinality(lost) < MaxLost
    /\ e \in (1..stripe) \ (answered \cup lost \cup arrived \cup inbox \cup handled)
    /\ lost' = lost \cup {e}
    /\ UNCHANGED <<stripe, answered, arrived, events, work, lock, plan, reward, stops>>

\* A plane is sent a delivery, as often as Stripe likes, also of an event answered already, and stores the event unless it
\* was. A plane that stops before that leaves all as if Stripe had not sent it, so the two are one step, but for "early".
Deliver(e) ==
    /\ e \in (1..stripe) \ (lost \cup arrived \cup inbox \cup handled)
    /\ IF Mode = "early"
         THEN /\ answered' = answered \cup {e}
              /\ arrived' = arrived \cup {e}
              /\ UNCHANGED inbox
         ELSE /\ inbox' = inbox \cup {e}
              /\ UNCHANGED <<answered, arrived>>
    /\ UNCHANGED <<stripe, lost, handled, work, lock, plan, reward, stops>>

\* "early" alone: the event answered is stored, or its plane stops first.
Keep(e) ==
    /\ e \in arrived
    /\ arrived' = arrived \ {e}
    /\ inbox' = inbox \cup {e}
    /\ UNCHANGED <<stripe, answered, lost, handled, work, lock, plan, reward, stops>>

StopBeforeKept(e) ==
    /\ stops < MaxStop
    /\ e \in arrived
    /\ arrived' = arrived \ {e}
    /\ stops' = stops + 1
    /\ UNCHANGED <<stripe, answered, lost, events, work, lock, plan, reward>>

\* The 2xx, which Stripe takes as the event delivered. One that does not reach it leaves the event to be sent again.
Answer(e) ==
    /\ e \in (inbox \cup handled) \ answered
    /\ answered' = answered \cup {e}
    /\ UNCHANGED <<stripe, lost, arrived, events, work, lock, plan, reward, stops>>

\* A plane takes a stored event to handle. Another may have it as well.
Take(p, e) ==
    /\ pc[p] = "idle"
    /\ e \in inbox
    /\ taken' = [taken EXCEPT ![p] = e]
    /\ inbox' = IF Mode = "dropped" THEN inbox \ {e} ELSE inbox
    /\ pc' = [pc EXCEPT ![p] = "taken"]
    /\ UNCHANGED <<stripe, deliveries, handled, seen, lock, plan, reward, stops>>

\* A plane looks with no event to answer.
Look(p) ==
    /\ Mode # "events"
    /\ pc[p] = "idle"
    /\ taken' = [taken EXCEPT ![p] = 0]
    /\ pc' = [pc EXCEPT ![p] = "taken"]
    /\ UNCHANGED <<stripe, deliveries, events, seen, lock, plan, reward, stops>>

\* The team's billing lock, a Postgres advisory lock; "unlocked" goes on without it.
Lock(p) ==
    /\ pc[p] = "taken"
    /\ IF Mode = "unlocked"
         THEN UNCHANGED lock
         ELSE /\ lock = None
              /\ lock' = p
    /\ pc' = [pc EXCEPT ![p] = "locked"]
    /\ UNCHANGED <<stripe, deliveries, events, taken, seen, plan, reward, stops>>

\* Reading the subscription from Stripe, or taking the event's own copy.
Read(p) ==
    /\ pc[p] = "locked"
    /\ seen' = [seen EXCEPT ![p] = IF Mode = "payload" /\ taken[p] # 0 THEN taken[p] ELSE stripe]
    /\ pc' = [pc EXCEPT ![p] = "read"]
    /\ UNCHANGED <<stripe, deliveries, events, taken, lock, plan, reward, stops>>

\* Storing what was read, saying so when it is not what was stored, and giving the lock back.
Store(p) ==
    /\ pc[p] = "read"
    /\ stored' = seen[p]
    /\ high' = IF seen[p] > high THEN seen[p] ELSE high
    /\ said' = IF seen[p] # stored THEN said + 1 ELSE said
    /\ lock' = IF lock = p THEN None ELSE lock
    /\ pc' = [pc EXCEPT ![p] = "stored"]
    /\ seen' = [seen EXCEPT ![p] = 0]
    /\ UNCHANGED <<stripe, deliveries, events, taken, reward, stops>>

\* The event is noted as handled, after what it was sent for is stored.
Settle(p) ==
    /\ pc[p] = "stored"
    /\ inbox' = inbox \ {taken[p]}
    /\ handled' = IF taken[p] = 0 THEN handled ELSE handled \cup {taken[p]}
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ taken' = [taken EXCEPT ![p] = 0]
    /\ UNCHANGED <<stripe, deliveries, seen, lock, plan, reward, stops>>

\* A plane stops or fails part way: its lock goes, and an event it was handling stays as stored.
Stop(p) ==
    /\ stops < MaxStop
    /\ pc[p] # "idle"
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ taken' = [taken EXCEPT ![p] = 0]
    /\ seen' = [seen EXCEPT ![p] = 0]
    /\ lock' = IF lock = p THEN None ELSE lock
    /\ stops' = stops + 1
    /\ UNCHANGED <<stripe, deliveries, events, plan, reward>>

\* A paid invoice of someone the team referred: the lock, the row as it is, then the row again with its customer.
AwardLock ==
    /\ award = "due"
    /\ IF Mode = "award"
         THEN UNCHANGED lock
         ELSE /\ lock = None
              /\ lock' = Award
    /\ award' = "locked"
    /\ UNCHANGED <<stripe, deliveries, events, work, plan, row, stops>>

AwardRead ==
    /\ award = "locked"
    /\ row' = stored
    /\ award' = "read"
    /\ UNCHANGED <<stripe, deliveries, events, work, lock, plan, stops>>

AwardStore ==
    /\ award = "read"
    /\ stored' = row
    /\ row' = 0
    /\ award' = "done"
    /\ lock' = IF lock = Award THEN None ELSE lock
    /\ UNCHANGED <<stripe, deliveries, events, work, high, said, stops>>

Next ==
    \/ Change
    \/ \E e \in Events : Lose(e) \/ Deliver(e) \/ Keep(e) \/ Answer(e) \/ StopBeforeKept(e)
    \/ AwardLock \/ AwardRead \/ AwardStore
    \/ \E p \in Planes :
        \/ \E e \in Events : Take(p, e)
        \/ Look(p)
        \/ Lock(p)
        \/ Read(p)
        \/ Store(p)
        \/ Settle(p)
        \/ Stop(p)

\* Stripe sends an event it had no 2xx for again, and stored events are taken up in time, however often a plane looks.
Fairness ==
    /\ \A e \in Events :
        /\ WF_vars(e \notin answered /\ Deliver(e))
        /\ WF_vars(Keep(e))
        /\ WF_vars(Answer(e))
    /\ SF_vars(\E p \in Planes, e \in Events : Take(p, e))
    /\ \A p \in Planes :
        /\ WF_vars(Look(p))
        /\ SF_vars(Lock(p))
        /\ WF_vars(Read(p))
        /\ WF_vars(Store(p))
        /\ WF_vars(Settle(p))
    /\ WF_vars(AwardRead)
    /\ WF_vars(AwardStore)

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* What must never happen: the stored plan going back to a state older     *)
(* than one already stored (a lapsed plan shown as on, or the reverse).    *)
(***************************************************************************)
NeverGoesBack == stored = high

(***************************************************************************)
(* Nor the activity log telling of one change twice, however often its     *)
(* event is delivered and whoever handles it.                              *)
(***************************************************************************)
SaidOnce == said <= stored

(***************************************************************************)
(* What must happen: once Stripe stops changing it, the stored plan is     *)
(* what Stripe holds, and stays so.                                        *)
(***************************************************************************)
CatchesUp == <>[](stored = stripe)

(***************************************************************************)
(* And an event Stripe had a 2xx for is handled in the end: Stripe sends   *)
(* it no more, and not all that an event is for is found by looking (a     *)
(* paid invoice's credit is not).                                          *)
(***************************************************************************)
AcceptedIsHandled == \A e \in Events : (e \in answered) ~> (e \in handled)
=============================================================================
