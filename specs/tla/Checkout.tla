------------------------------ MODULE Checkout ------------------------------
(***************************************************************************)
(* A team asking for a Stripe Checkout link (decision 0087;               *)
(* `billing.checkout` in crates/application).                              *)
(*                                                                         *)
(* People ask from two tabs, or two people of one team ask, through two    *)
(* control planes, at once, and again after paying, after a link expired   *)
(* or after a plan lapsed. Each asks under the team's billing lock (a      *)
(* Postgres advisory lock): it reads the session it kept before from       *)
(* Stripe, then gives that link again, says the plan is on, or makes a new *)
(* session in Stripe, keeps it, and gives its link. A control plane may    *)
(* stop between any two steps, dropping the lock. Meanwhile people pay at  *)
(* a link they were given (once at most: Stripe completes a session once), *)
(* links expire, plans lapse unpaid and are paid again or end, and the     *)
(* webhook stores the plan's standing, later than Stripe has it.           *)
(*                                                                         *)
(* An ask may name a promotion code, which a session takes only as it is   *)
(* made. So a link still open is no answer to it: the session is ended at  *)
(* Stripe first, which ends none that was paid, and then one is made.      *)
(*                                                                         *)
(* Mode "locked" (the design). "unlocked": the same steps without the      *)
(* lock. "trusting": decides by the standing its own store holds, as the   *)
(* webhook left it, instead of asking Stripe about the session it kept.    *)
(* "promo": a code makes a new session beside the one still open, as it    *)
(* did until 21 December 2026.                                             *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Asks,       \* requests that may run at once
    Sessions,   \* checkout sessions Stripe may make, each once
    MaxStop,    \* how many times a control plane may stop part way
    Mode

None == "none"

VARIABLES
    state,      \* state[s]: "unmade", "open", "complete" or "expired", in Stripe
    sub,        \* sub[s]: the subscription session s made: "none", "live", "unpaid" or "ended"
    given,      \* given[s]: whether anyone was given s's link
    kept,       \* the session the team's billing row keeps, or None
    plan,       \* the standing the store holds, as the webhook last stored it: TRUE when on
    lock,       \* the request holding the team's billing lock, or None
    pc,         \* pc[a]: "idle", "locked", "looked" or "made"
    looked,     \* looked[a]: what request a found: "nothing", "open", "live", "unpaid" or "over"
    at,         \* at[a]: the session it looked at
    made,       \* made[a]: the session it made
    stops

vars == <<state, sub, given, kept, plan, lock, pc, looked, at, made, stops>>

TypeOK ==
    /\ state \in [Sessions -> {"unmade", "open", "complete", "expired"}]
    /\ sub \in [Sessions -> {"none", "live", "unpaid", "ended"}]
    /\ given \in [Sessions -> BOOLEAN]
    /\ kept \in Sessions \cup {None}
    /\ plan \in BOOLEAN
    /\ lock \in Asks \cup {None}
    /\ pc \in [Asks -> {"idle", "locked", "looked", "made"}]
    /\ looked \in [Asks -> {"nothing", "open", "live", "unpaid", "over"}]
    /\ at \in [Asks -> Sessions \cup {None}]
    /\ made \in [Asks -> Sessions \cup {None}]
    /\ stops \in 0..MaxStop

Init ==
    /\ state = [s \in Sessions |-> "unmade"]
    /\ sub = [s \in Sessions |-> "none"]
    /\ given = [s \in Sessions |-> FALSE]
    /\ kept = None
    /\ plan = FALSE
    /\ lock = None
    /\ pc = [a \in Asks |-> "idle"]
    /\ looked = [a \in Asks |-> "nothing"]
    /\ at = [a \in Asks |-> None]
    /\ made = [a \in Asks |-> None]
    /\ stops = 0

Release(a) == lock' = IF lock = a THEN None ELSE lock

\* A person asks; the request takes the team's billing lock ("unlocked" goes on without it).
Begin(a) ==
    /\ pc[a] = "idle"
    /\ IF Mode = "unlocked"
         THEN UNCHANGED lock
         ELSE /\ lock = None
              /\ lock' = a
    /\ pc' = [pc EXCEPT ![a] = "locked"]
    /\ UNCHANGED <<state, sub, given, kept, plan, looked, at, made, stops>>

\* What the session kept before is now, read from Stripe; "trusting" reads its own store's standing instead.
Found(s) ==
    IF s = None THEN "nothing"
    ELSE IF state[s] = "open" THEN "open"
    ELSE IF state[s] = "complete" /\ sub[s] = "live" THEN "live"
    ELSE IF state[s] = "complete" /\ sub[s] = "unpaid" THEN "unpaid"
    ELSE "over"

Look(a) ==
    /\ pc[a] = "locked"
    /\ looked' = [looked EXCEPT ![a] = IF Mode = "trusting"
                                         THEN (IF plan THEN "live" ELSE "nothing")
                                         ELSE Found(kept)]
    /\ at' = [at EXCEPT ![a] = kept]
    /\ pc' = [pc EXCEPT ![a] = "looked"]
    /\ UNCHANGED <<state, sub, given, kept, plan, lock, made, stops>>

\* On a plan, or a link still open: answered with no change.
Answer(a) ==
    /\ pc[a] = "looked"
    /\ looked[a] \in {"live", "open"}
    /\ pc' = [pc EXCEPT ![a] = "idle"]
    /\ Release(a)
    /\ UNCHANGED <<state, sub, given, kept, plan, looked, at, made, stops>>

\* A code named while the link is open: Stripe ends the session, or says it was paid meanwhile.
Retire(a) ==
    /\ pc[a] = "looked"
    /\ looked[a] = "open"
    /\ Mode # "promo"
    /\ IF state[at[a]] = "open"
         THEN /\ state' = [state EXCEPT ![at[a]] = "expired"]
              /\ looked' = [looked EXCEPT ![a] = "over"]
         ELSE /\ looked' = [looked EXCEPT ![a] = Found(at[a])]
              /\ UNCHANGED state
    /\ UNCHANGED <<sub, given, kept, plan, lock, pc, at, made, stops>>

\* Otherwise a new session in Stripe; a plan unpaid, which paying would bring back, is cancelled first.
Make(a, s) ==
    /\ pc[a] = "looked"
    /\ \/ looked[a] \in {"nothing", "unpaid", "over"}
       \/ Mode = "promo" /\ looked[a] = "open"
    /\ state[s] = "unmade"
    /\ sub' = IF looked[a] = "unpaid" THEN [sub EXCEPT ![at[a]] = "ended"] ELSE sub
    /\ state' = [state EXCEPT ![s] = "open"]
    /\ made' = [made EXCEPT ![a] = s]
    /\ pc' = [pc EXCEPT ![a] = "made"]
    /\ UNCHANGED <<given, kept, plan, lock, looked, at, stops>>

\* Kept in the team's row, then its link given: the answer goes once the row is written.
Keep(a) ==
    /\ pc[a] = "made"
    /\ kept' = made[a]
    /\ given' = [given EXCEPT ![made[a]] = TRUE]
    /\ pc' = [pc EXCEPT ![a] = "idle"]
    /\ Release(a)
    /\ UNCHANGED <<state, sub, plan, looked, at, made, stops>>

\* A control plane stops part way: its lock goes with its connection, and nothing it had not answered is given.
Stop(a) ==
    /\ stops < MaxStop
    /\ pc[a] # "idle"
    /\ pc' = [pc EXCEPT ![a] = "idle"]
    /\ Release(a)
    /\ stops' = stops + 1
    /\ UNCHANGED <<state, sub, given, kept, plan, looked, at, made>>

\* People and Stripe: paying at a link given, a link expiring, a plan lapsing unpaid, paid again, or ending.
Pay(s) ==
    /\ state[s] = "open"
    /\ given[s]
    /\ state' = [state EXCEPT ![s] = "complete"]
    /\ sub' = [sub EXCEPT ![s] = "live"]
    /\ UNCHANGED <<given, kept, plan, lock, pc, looked, at, made, stops>>

Expire(s) ==
    /\ state[s] = "open"
    /\ state' = [state EXCEPT ![s] = "expired"]
    /\ UNCHANGED <<sub, given, kept, plan, lock, pc, looked, at, made, stops>>

Lapse(s) ==
    /\ sub[s] = "live"
    /\ sub' = [sub EXCEPT ![s] = "unpaid"]
    /\ UNCHANGED <<state, given, kept, plan, lock, pc, looked, at, made, stops>>

Revive(s) ==
    /\ sub[s] = "unpaid"
    /\ sub' = [sub EXCEPT ![s] = "live"]
    /\ UNCHANGED <<state, given, kept, plan, lock, pc, looked, at, made, stops>>

End(s) ==
    /\ sub[s] \in {"live", "unpaid"}
    /\ sub' = [sub EXCEPT ![s] = "ended"]
    /\ UNCHANGED <<state, given, kept, plan, lock, pc, looked, at, made, stops>>

\* The webhook storing the standing, whenever it gets there.
Sync ==
    /\ plan' = \E s \in Sessions : sub[s] = "live"
    /\ UNCHANGED <<state, sub, given, kept, lock, pc, looked, at, made, stops>>

Next ==
    \/ \E a \in Asks :
        \/ Begin(a) \/ Look(a) \/ Answer(a) \/ Retire(a) \/ Keep(a) \/ Stop(a)
        \/ \E s \in Sessions : Make(a, s)
    \/ \E s \in Sessions : Pay(s) \/ Expire(s) \/ Lapse(s) \/ Revive(s) \/ End(s)
    \/ Sync

Spec == Init /\ [][Next]_vars

(***************************************************************************)
(* What must never happen: a team paying for two plans at once.            *)
(***************************************************************************)
OneLivePlan == Cardinality({s \in Sessions : sub[s] = "live"}) <= 1
=============================================================================
