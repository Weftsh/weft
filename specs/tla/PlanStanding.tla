---------------------------- MODULE PlanStanding ----------------------------
(***************************************************************************)
(* A team's plan as Stripe's webhooks report it (decision 0087; the route  *)
(* POST /v1/billing/stripe in bins/control-plane).                         *)
(*                                                                         *)
(* Stripe changes the team's subscription now and then (paid, past due,    *)
(* cancelled), and sends an event for each change, again and again until   *)
(* a control plane answers it 2xx, so an event may arrive twice, late, or  *)
(* after a newer one. Control planes take deliveries at the same time and  *)
(* may stop at any step; a stopped one drops the billing lock it held, as  *)
(* Postgres does with the connection. The subscription's state is modelled *)
(* as how many changes it has had, so a newer state is a larger number.    *)
(*                                                                         *)
(* Mode "fetch" (the design): under the team's billing lock, read the      *)
(* subscription from Stripe as it is now, store it, then answer 2xx.       *)
(* "payload": store the state the event carried. "unlocked": read from     *)
(* Stripe without the lock. "early": answer 2xx as the delivery arrives,   *)
(* before storing.                                                         *)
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
EXTENDS Naturals

CONSTANTS
    Planes,     \* control planes taking Stripe's deliveries
    MaxChange,  \* how many times Stripe changes the subscription
    MaxStop,    \* how many times a control plane may stop part way
    MaxLost,    \* how many events never arrive
    Mode

None == "none"
Award == "award"

VARIABLES
    stripe,     \* the subscription as Stripe holds it: how many changes it has had
    pending,    \* the events Stripe has had no 2xx for, by the state each carried
    pc,         \* pc[p]: "idle", "taken", "locked" or "read"
    taken,      \* taken[p]: the event plane p is answering, or 0 when it looks with none
    seen,       \* seen[p]: the state plane p read, or took from the event
    lock,       \* the plane holding the team's billing lock, or None
    stored,     \* the state the control plane stored
    high,       \* the newest state ever stored
    award,      \* the reward: "due", "locked", "read" or "done"
    row,        \* the stored state the reward read, and stores again with the customer
    stops,
    lost        \* how many events were lost

plan == <<stripe, pending, pc, taken, seen, stored, high, stops, lost>>
vars == <<stripe, pending, pc, taken, seen, lock, stored, high, award, row, stops, lost>>

States == 0..MaxChange

TypeOK ==
    /\ stripe \in States
    /\ pending \subseteq (States \ {0})
    /\ pc \in [Planes -> {"idle", "taken", "locked", "read"}]
    /\ taken \in [Planes -> States]
    /\ seen \in [Planes -> States]
    /\ lock \in Planes \cup {None, Award}
    /\ stored \in States
    /\ high \in States
    /\ award \in {"due", "locked", "read", "done"}
    /\ row \in States
    /\ stops \in 0..MaxStop
    /\ lost \in 0..MaxLost

Init ==
    /\ stripe = 0
    /\ pending = {}
    /\ pc = [p \in Planes |-> "idle"]
    /\ taken = [p \in Planes |-> 0]
    /\ seen = [p \in Planes |-> 0]
    /\ lock = None
    /\ stored = 0
    /\ high = 0
    /\ award = "due"
    /\ row = 0
    /\ stops = 0
    /\ lost = 0

\* The subscription changes in Stripe, which queues an event carrying its new state.
Change ==
    /\ stripe < MaxChange
    /\ stripe' = stripe + 1
    /\ pending' = pending \cup {stripe + 1}
    /\ UNCHANGED <<pc, taken, seen, lock, stored, high, stops, award, row, lost>>

\* An event never arrives.
Lose(e) ==
    /\ lost < MaxLost
    /\ e \in pending
    /\ pending' = pending \ {e}
    /\ lost' = lost + 1
    /\ UNCHANGED <<stripe, pc, taken, seen, lock, stored, high, stops, award, row>>

\* A plane is sent a delivery: any event not yet answered, as often as Stripe likes.
Take(p, e) ==
    /\ pc[p] = "idle"
    /\ e \in pending
    /\ taken' = [taken EXCEPT ![p] = e]
    /\ pending' = IF Mode = "early" THEN pending \ {e} ELSE pending
    /\ pc' = [pc EXCEPT ![p] = "taken"]
    /\ UNCHANGED <<stripe, seen, lock, stored, high, stops, award, row, lost>>

\* A plane looks with no event to answer.
Look(p) ==
    /\ Mode \in {"fetch", "unlocked", "award"}
    /\ pc[p] = "idle"
    /\ taken' = [taken EXCEPT ![p] = 0]
    /\ pc' = [pc EXCEPT ![p] = "taken"]
    /\ UNCHANGED <<stripe, pending, seen, lock, stored, high, stops, award, row, lost>>

\* The team's billing lock, a Postgres advisory lock; "unlocked" goes on without it.
Lock(p) ==
    /\ pc[p] = "taken"
    /\ IF Mode = "unlocked"
         THEN UNCHANGED lock
         ELSE /\ lock = None
              /\ lock' = p
    /\ pc' = [pc EXCEPT ![p] = "locked"]
    /\ UNCHANGED <<stripe, pending, taken, seen, stored, high, stops, award, row, lost>>

\* Reading the subscription from Stripe, or taking the event's own copy.
Read(p) ==
    /\ pc[p] = "locked"
    /\ seen' = [seen EXCEPT ![p] = IF Mode = "payload" THEN taken[p] ELSE stripe]
    /\ pc' = [pc EXCEPT ![p] = "read"]
    /\ UNCHANGED <<stripe, pending, taken, lock, stored, high, stops, award, row, lost>>

\* Storing what was read, then answering 2xx, which Stripe takes as the event delivered.
Store(p) ==
    /\ pc[p] = "read"
    /\ stored' = seen[p]
    /\ high' = IF seen[p] > high THEN seen[p] ELSE high
    /\ pending' = pending \ {taken[p]}
    /\ lock' = IF lock = p THEN None ELSE lock
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<stripe, taken, seen, stops, award, row, lost>>

\* A plane stops part way: its transaction and lock go, and the event stays unanswered unless answered early.
Stop(p) ==
    /\ stops < MaxStop
    /\ pc[p] # "idle"
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ lock' = IF lock = p THEN None ELSE lock
    /\ stops' = stops + 1
    /\ UNCHANGED <<stripe, pending, taken, seen, stored, high, award, row, lost>>

\* A paid invoice of someone the team referred: the lock, the row as it is, then the row again with its customer.
AwardLock ==
    /\ award = "due"
    /\ IF Mode = "award"
         THEN UNCHANGED lock
         ELSE /\ lock = None
              /\ lock' = Award
    /\ award' = "locked"
    /\ UNCHANGED plan
    /\ UNCHANGED row

AwardRead ==
    /\ award = "locked"
    /\ row' = stored
    /\ award' = "read"
    /\ UNCHANGED plan
    /\ UNCHANGED lock

AwardStore ==
    /\ award = "read"
    /\ stored' = row
    /\ award' = "done"
    /\ lock' = IF lock = Award THEN None ELSE lock
    /\ UNCHANGED <<stripe, pending, pc, taken, seen, high, row, stops, lost>>

Next ==
    \/ Change
    \/ \E e \in pending : Lose(e)
    \/ AwardLock \/ AwardRead \/ AwardStore
    \/ \E p \in Planes :
        \/ \E e \in pending : Take(p, e)
        \/ Look(p)
        \/ Lock(p)
        \/ Read(p)
        \/ Store(p)
        \/ Stop(p)

Fairness ==
    /\ \A p \in Planes :
        /\ WF_vars(\E e \in pending : Take(p, e))
        /\ WF_vars(Look(p))
        /\ SF_vars(Lock(p))
        /\ WF_vars(Read(p))
        /\ WF_vars(Store(p))
    /\ WF_vars(AwardRead)
    /\ WF_vars(AwardStore)

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* What must never happen: the stored plan going back to a state older     *)
(* than one already stored (a lapsed plan shown as on, or the reverse).    *)
(***************************************************************************)
NeverGoesBack == stored = high

(***************************************************************************)
(* What must happen: once Stripe stops changing it, the stored plan is     *)
(* what Stripe holds, and stays so.                                        *)
(***************************************************************************)
CatchesUp == <>[](stored = stripe)
=============================================================================
