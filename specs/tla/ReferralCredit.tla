--------------------------- MODULE ReferralCredit ---------------------------
(***************************************************************************)
(* A referral's credit, given once (decision 0198;                         *)
(* crates/application/src/referrals.rs, credit_balance in                  *)
(* crates/adapters/stripe/src/lib.rs).                                     *)
(*                                                                         *)
(* Stripe says that an invoice was paid, again and again: twice at once,   *)
(* or a month later for the next one. Each word begins a try, while the    *)
(* referral is pending: the customer the credit goes to is kept first (the *)
(* team may be billed as another by the next try), Stripe is asked, and    *)
(* what it gave is written on the referral. A try may end at any step: its *)
(* answer lost, the store out of reach, the control plane gone. Stripe     *)
(* answers a key it was asked under with what it first gave, for a day,    *)
(* and then forgets the key; no try lasts that long.                       *)
(*                                                                         *)
(* Mode "looked": before it asks, a try looks at the customer for a credit *)
(* made for this referral, which says so, and writes that down instead.    *)
(* "keyed", as it was: the key alone. "current": it looks, but asks for    *)
(* whichever customer the team is billed as by then.                       *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Tries,
    Mode

Customers == {"first", "second"}
None == "none"

VARIABLES
    billed,     \* the customer the referrer's team is billed as
    kept,       \* the customer written on the referral, or none
    credited,   \* the referral is marked credited
    given,      \* at Stripe: how many credits each customer has for the referral
    keys,       \* the customers whose key Stripe remembers
    pc,         \* each try: "idle", "kept", "looked", "given", or "over"
    for         \* the customer each try goes to

vars == <<billed, kept, credited, given, keys, pc, for>>

TypeOK ==
    /\ billed \in Customers
    /\ kept \in Customers \cup {None}
    /\ credited \in BOOLEAN
    /\ given \in [Customers -> 0..Cardinality(Tries)]
    /\ keys \subseteq Customers
    /\ pc \in [Tries -> {"idle", "kept", "looked", "given", "over"}]
    /\ for \in [Tries -> Customers \cup {None}]

Init ==
    /\ billed = "first"
    /\ kept = None
    /\ credited = FALSE
    /\ given = [c \in Customers |-> 0]
    /\ keys = {}
    /\ pc = [t \in Tries |-> "idle"]
    /\ for = [t \in Tries |-> None]

At(t, step) == pc' = [pc EXCEPT ![t] = step]

\* A paid invoice begins a try: the first customer kept is the one it asks for.
Begin(t) ==
    /\ pc[t] = "idle"
    /\ IF credited THEN At(t, "over") /\ UNCHANGED <<kept, for>>
       ELSE LET customer == IF kept = None \/ Mode = "current" THEN billed ELSE kept
            IN  /\ kept' = customer
                /\ for' = [for EXCEPT ![t] = customer]
                /\ At(t, "kept")
    /\ UNCHANGED <<billed, credited, given, keys>>

Look(t) ==
    /\ pc[t] = "kept"
    /\ IF Mode # "keyed" /\ given[for[t]] > 0 THEN At(t, "given") ELSE At(t, "looked")
    /\ UNCHANGED <<billed, kept, credited, given, keys, for>>

\* Stripe gives the credit, unless it remembers the key: then it answers with what it gave.
Ask(t) ==
    /\ pc[t] = "looked"
    /\ IF for[t] \in keys THEN UNCHANGED <<given, keys>>
       ELSE /\ given' = [given EXCEPT ![for[t]] = @ + 1]
            /\ keys' = keys \cup {for[t]}
    /\ At(t, "given")
    /\ UNCHANGED <<billed, kept, credited, for>>

Mark(t) ==
    /\ pc[t] = "given"
    /\ credited' = TRUE
    /\ At(t, "over")
    /\ UNCHANGED <<billed, kept, given, keys, for>>

\* It ends where it is, and nobody hears what it came to.
Stop(t) ==
    /\ pc[t] \in {"kept", "looked", "given"}
    /\ At(t, "over")
    /\ UNCHANGED <<billed, kept, credited, given, keys, for>>

\* The referrer pays for a plan through a checkout made before they had a customer.
BilledAsAnother ==
    /\ billed = "first"
    /\ billed' = "second"
    /\ UNCHANGED <<kept, credited, given, keys, pc, for>>

\* A day goes by.
Forget ==
    /\ keys # {}
    /\ \A t \in Tries : pc[t] \in {"idle", "over"}
    /\ keys' = {}
    /\ UNCHANGED <<billed, kept, credited, given, pc, for>>

Rest ==
    /\ \A t \in Tries : pc[t] = "over"
    /\ UNCHANGED vars

Next ==
    \/ \E t \in Tries : Begin(t) \/ Look(t) \/ Ask(t) \/ Mark(t) \/ Stop(t)
    \/ BilledAsAnother
    \/ Forget
    \/ Rest

Spec == Init /\ [][Next]_vars

(* However many invoices are paid, and however far apart, one credit is given for a referral at most. *)
GivenOnce == given["first"] + given["second"] <= 1

(* What a referral says it credited was given. *)
CreditedIsGiven == credited => given["first"] + given["second"] > 0
=============================================================================
