--------------------------- MODULE ReferralReward ---------------------------
(***************************************************************************)
(* The credit a referrer gets once the team they referred has paid         *)
(* (decision 0198).                                                        *)
(*                                                                         *)
(* Several may give it at once: control planes handling Stripe's event,    *)
(* and the pass that looks for paid invoices whose event never came. Each  *)
(* try writes on the referral which Stripe customer the credit is for,     *)
(* looks whether that customer has it, sends it if not, and marks the      *)
(* referral. It may stop, or run out of time, at any step; what it sent    *)
(* is then still on its way, and lands or not.                             *)
(*                                                                         *)
(* Stripe takes a key once, and forgets it after a day. A try is given     *)
(* minutes, so no key is forgotten between a try's look and the landing of *)
(* what it sent: `Bounded`. The key is the customer's, as each customer's  *)
(* has its own.                                                            *)
(*                                                                         *)
(* Meanwhile the referrer may pay at a checkout opened earlier, which      *)
(* gives them another customer, and the operator may delete a customer.    *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Hooks,          \* control planes that handle the event
    Passes,         \* control planes that look with no event
    Customers,
    MaxStops,
    MaxSwitches,    \* how often the referrer gets another customer
    MaxGone,        \* how many customers are deleted at Stripe
    Looks,          \* FALSE: the key alone stops a second credit
    Written,        \* FALSE: the credit goes to whoever the referrer is now
    WritesMove,     \* FALSE: the customer in place of a deleted one is not written
    Bounded         \* FALSE: a try may take longer than Stripe keeps a key

None == "none"
Tries == Hooks \cup Passes

VARIABLES
    arrives,    \* whether the event ever arrives
    marked,     \* the referral is credited
    for,        \* the customer written on the referral, or None
    now,        \* the referrer's customer in Weft's store
    gone,       \* the customers deleted at Stripe
    credits,    \* how often each customer was credited
    keys,       \* the keys Stripe remembers
    pc,         \* "idle", "chosen", "looked", "sent" or "made"
    to,         \* the customer each try credits
    flying,     \* the credits sent and not landed: <<try, customer>>, the try None once it stopped
    stops, switches

vars == <<arrives, marked, for, now, gone, credits, keys, pc, to, flying, stops, switches>>
stripe == <<gone, credits, keys>>

TypeOK ==
    /\ arrives \in BOOLEAN /\ marked \in BOOLEAN
    /\ for \in Customers \cup {None}
    /\ now \in Customers
    /\ gone \subseteq Customers
    /\ credits \in [Customers -> 0..3]
    /\ keys \subseteq Customers
    /\ pc \in [Tries -> {"idle", "chosen", "looked", "sent", "made"}]
    /\ to \in [Tries -> Customers \cup {None}]
    /\ flying \subseteq (Tries \cup {None}) \X Customers
    /\ stops \in 0..MaxStops /\ switches \in 0..MaxSwitches

Init ==
    /\ arrives \in BOOLEAN
    /\ marked = FALSE
    /\ for = None
    /\ now \in Customers
    /\ gone = {}
    /\ credits = [c \in Customers |-> 0]
    /\ keys = {}
    /\ pc = [t \in Tries |-> "idle"]
    /\ to = [t \in Tries |-> None]
    /\ flying = {}
    /\ stops = 0 /\ switches = 0

\* The first customer written stands. "Written" FALSE: the one the referrer has now.
Choose(t) ==
    /\ pc[t] = "idle" /\ ~marked
    /\ t \in Hooks => arrives
    /\ for' = IF for = None THEN now ELSE for
    /\ to' = [to EXCEPT ![t] = IF Written THEN for' ELSE now]
    /\ pc' = [pc EXCEPT ![t] = "chosen"]
    /\ UNCHANGED <<arrives, marked, now, stripe, flying, stops, switches>>

\* Stripe has no such customer: the one the referrer has now, or a new one if that is it, written in its place unless
\* another try did so first.
Move(t) ==
    /\ pc[t] \in {"chosen", "looked"} /\ to[t] \in gone
    /\ \E c \in Customers \ gone :
        /\ now \notin gone => c = now
        /\ now' = c
        /\ for' = IF WritesMove /\ for = to[t] THEN c ELSE for
        /\ to' = [to EXCEPT ![t] = IF WritesMove /\ Written THEN for' ELSE c]
    /\ pc' = [pc EXCEPT ![t] = "chosen"]
    /\ UNCHANGED <<arrives, marked, stripe, flying, stops, switches>>

Look(t) ==
    /\ pc[t] = "chosen" /\ to[t] \notin gone
    /\ pc' = [pc EXCEPT ![t] = IF Looks /\ credits[to[t]] > 0 THEN "made" ELSE "looked"]
    /\ UNCHANGED <<arrives, marked, for, now, stripe, to, flying, stops, switches>>

Send(t) ==
    /\ pc[t] = "looked" /\ to[t] \notin gone
    /\ flying' = flying \cup {<<t, to[t]>>}
    /\ pc' = [pc EXCEPT ![t] = "sent"]
    /\ UNCHANGED <<arrives, marked, for, now, stripe, to, stops, switches>>

\* A credit lands: made once for a key Stripe remembers, refused for a customer it has no more.
Land(f) ==
    /\ f \in flying
    /\ flying' = flying \ {f}
    /\ IF f[2] \in gone \/ f[2] \in keys
         THEN UNCHANGED <<credits, keys>>
         ELSE /\ credits' = [credits EXCEPT ![f[2]] = @ + 1]
              /\ keys' = keys \cup {f[2]}
    /\ pc' = IF f[1] = None THEN pc
             ELSE [pc EXCEPT ![f[1]] = IF f[2] \in gone THEN "looked" ELSE "made"]
    /\ UNCHANGED <<arrives, marked, for, now, gone, to, stops, switches>>

Mark(t) ==
    /\ pc[t] = "made"
    /\ marked' = TRUE
    /\ pc' = [pc EXCEPT ![t] = "idle"]
    /\ to' = [to EXCEPT ![t] = None]
    /\ UNCHANGED <<arrives, for, now, stripe, flying, stops, switches>>

Stop(t) ==
    /\ stops < MaxStops /\ pc[t] # "idle"
    /\ stops' = stops + 1
    /\ pc' = [pc EXCEPT ![t] = "idle"]
    /\ to' = [to EXCEPT ![t] = None]
    /\ flying' = {IF f[1] = t THEN <<None, f[2]>> ELSE f : f \in flying}
    /\ UNCHANGED <<arrives, marked, for, now, stripe, switches>>

Forget(c) ==
    /\ c \in keys
    /\ Bounded => /\ \A t \in Tries : ~(to[t] = c /\ pc[t] \in {"looked", "sent"})
                  /\ \A f \in flying : f[2] # c
    /\ keys' = keys \ {c}
    /\ UNCHANGED <<arrives, marked, for, now, gone, credits, pc, to, flying, stops, switches>>

Switch(c) ==
    /\ switches < MaxSwitches /\ c \notin gone /\ c # now
    /\ switches' = switches + 1
    /\ now' = c
    /\ UNCHANGED <<arrives, marked, for, stripe, pc, to, flying, stops>>

Delete(c) ==
    /\ Cardinality(gone) < MaxGone /\ c \notin gone
    /\ gone' = gone \cup {c}
    /\ UNCHANGED <<arrives, marked, for, now, credits, keys, pc, to, flying, stops, switches>>

Rest == marked /\ flying = {} /\ UNCHANGED vars

Step(t) == Choose(t) \/ Move(t) \/ Look(t) \/ Send(t) \/ Mark(t)

Next ==
    \/ \E t \in Tries : Step(t) \/ Stop(t)
    \/ \E f \in flying : Land(f)
    \/ \E c \in Customers : Forget(c) \/ Switch(c) \/ Delete(c)
    \/ (~arrives /\ Passes = {} /\ UNCHANGED vars)
    \/ Rest

Spec ==
    /\ Init /\ [][Next]_vars
    /\ \A t \in Tries : WF_vars(Step(t))
    /\ \A f \in (Tries \cup {None}) \X Customers : WF_vars(Land(f))

RECURSIVE Sum(_)
Sum(S) == IF S = {} THEN 0 ELSE LET c == CHOOSE x \in S : TRUE IN credits[c] + Sum(S \ {c})

(* Never two credits for one referral. One on a deleted customer went with it. *)
OneCredit == Sum(Customers \ gone) <= 1

(* A referral marked as credited has a credit, unless its customer is gone. *)
MarkedIsCredited == marked => Sum(Customers) >= 1

(* The referrer is credited in the end, also when the event never arrives. *)
CreditedInTheEnd == <>marked
=============================================================================
