-------------------------- MODULE ServicePassword --------------------------
(***************************************************************************)
(* The password of the role `weft` in the Postgres of one service          *)
(* (decision 2377, crates/domain/src/marketplace/postgres.rs), which every *)
(* linked project signs in as. A linked app may change that password or    *)
(* take it away, at once or in a transaction it leaves open, until it is   *)
(* unlinked, which ends its sessions. Beside Postgres a loop sets the      *)
(* password back to the one in `DATABASE_URL`.                             *)
(*                                                                         *)
(* A try of the loop looks whether what Postgres keeps is still what the   *)
(* loop itself wrote last. If not, it writes the password in a transaction *)
(* of its own, and reads what Postgres then keeps before that ends. A      *)
(* write waits for a transaction that has the role's row; it fails where   *)
(* that one commits, and goes through where that one is undone. A try may  *)
(* also fail by itself, or be told that it did once it had been committed. *)
(* The service stops and starts, which ends all sessions, and the loop has *)
(* then forgotten what it wrote.                                           *)
(*                                                                         *)
(* Naive picks a broken service, for the must-fail configs:                *)
(*   "start"  sets the password back only at a start of the service;       *)
(*   "later"  reads what Postgres keeps after its transaction has ended;   *)
(*   "ends"   goes on with no other try once one has failed;               *)
(*   "exits"  lets the failure of a try out of the loop, whose parent is   *)
(*            Postgres: it takes that for a crash of its own.              *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    MaxChanges,     \* how often the app changes the password, committed or not
    MaxFails,       \* how often a try fails by itself
    MaxStops,       \* how often the service stops
    Naive           \* "none", "start", "later", "ends" or "exits"

VARIABLES
    password,   \* what Postgres keeps, as every new session sees it
    open,       \* what the app's open transaction would make of it, or None
    linked,     \* the app may reach the service
    up,         \* Postgres runs
    step,       \* where the loop is
    wrote,      \* what the loop knows Postgres kept once it had written, or None
    crashed,    \* a try made Postgres start anew
    changes, fails, stops

vars == <<password, open, linked, up, step, wrote, crashed, changes, fails, stops>>

None == "none"
First == "first"        \* the password in `DATABASE_URL`
Others == {"theirs", "taken away"}

Init ==
    /\ password = First
    /\ open = None
    /\ linked = TRUE
    /\ up = TRUE
    /\ step = "rests"
    /\ wrote = None
    /\ crashed = FALSE
    /\ changes = 0
    /\ fails = 0
    /\ stops = 0

-----------------------------------------------------------------------------
\* The app. It gets the role's row only while no other transaction has it.
MayChange == linked /\ up /\ open = None /\ step # "written" /\ changes < MaxChanges

Change(to) ==
    /\ MayChange
    /\ password' = to
    /\ changes' = changes + 1
    /\ UNCHANGED <<open, linked, up, step, wrote, crashed, fails, stops>>

Begin(to) ==
    /\ MayChange
    /\ open' = to
    /\ changes' = changes + 1
    /\ UNCHANGED <<password, linked, up, step, wrote, crashed, fails, stops>>

\* What a try that failed leaves of the loop.
AfterFailure == IF Naive = "ends" THEN "over" ELSE "rests"

\* A write that waited for this fails: the row is no longer the one it found.
Commit ==
    /\ open # None
    /\ password' = open
    /\ open' = None
    /\ step' = IF step = "waits" THEN AfterFailure ELSE step
    /\ crashed' = (crashed \/ (step = "waits" /\ Naive = "exits"))
    /\ UNCHANGED <<linked, up, wrote, changes, fails, stops>>

\* A write that waited for this goes through.
Undone ==
    /\ open' = None
    /\ step' = IF step = "waits" THEN "written" ELSE step

RollBack ==
    /\ open # None
    /\ Undone
    /\ UNCHANGED <<password, linked, up, wrote, crashed, changes, fails, stops>>

Unlink ==
    /\ linked
    /\ linked' = FALSE
    /\ Undone
    /\ UNCHANGED <<password, up, wrote, crashed, changes, fails, stops>>

-----------------------------------------------------------------------------
\* The loop.
Look ==
    /\ up
    /\ step = "rests"
    /\ password # wrote
    /\ Naive = "start" => wrote = None
    /\ step' = "writes"
    /\ UNCHANGED <<password, open, linked, up, wrote, crashed, changes, fails, stops>>

\* The app may have changed the password since the look: this writes over what is there by then.
Write ==
    /\ step = "writes"
    /\ step' = IF open = None THEN "written" ELSE "waits"
    /\ UNCHANGED <<password, open, linked, up, wrote, crashed, changes, fails, stops>>

\* The transaction ends, and with it what the loop read in it is what it knows.
End ==
    /\ step = "written"
    /\ password' = First
    /\ IF Naive = "later"
       THEN step' = "reads" /\ UNCHANGED wrote
       ELSE step' = "rests" /\ wrote' = First
    /\ UNCHANGED <<open, linked, up, crashed, changes, fails, stops>>

ReadLater ==
    /\ step = "reads"
    /\ wrote' = password
    /\ step' = "rests"
    /\ UNCHANGED <<password, open, linked, up, crashed, changes, fails, stops>>

Failed ==
    /\ step' = AfterFailure
    /\ crashed' = (crashed \/ Naive = "exits")
    /\ UNCHANGED <<open, linked, up, wrote, changes, stops>>

\* A write waits only so long.
GivesUpWaiting ==
    /\ step = "waits"
    /\ Failed
    /\ UNCHANGED <<password, fails>>

\* A try fails by itself; one that had written may have been committed all the same.
Fails ==
    /\ step \in {"writes", "waits", "written"}
    /\ fails < MaxFails
    /\ fails' = fails + 1
    /\ password' \in IF step = "written" THEN {password, First} ELSE {password}
    /\ Failed

-----------------------------------------------------------------------------
Stop ==
    /\ up
    /\ stops < MaxStops
    /\ stops' = stops + 1
    /\ up' = FALSE
    /\ open' = None
    /\ step' = "off"
    /\ wrote' = None
    /\ UNCHANGED <<password, linked, crashed, changes, fails>>

Start ==
    /\ ~up
    /\ up' = TRUE
    /\ step' = "rests"
    /\ UNCHANGED <<password, open, linked, wrote, crashed, changes, fails, stops>>

\* Nothing is left to do but to look again.
Rest == up /\ step = "rests" /\ password = wrote /\ UNCHANGED vars

Next ==
    \/ \E to \in Others : Change(to) \/ Begin(to)
    \/ Commit \/ RollBack \/ Unlink
    \/ Look \/ Write \/ End \/ ReadLater \/ GivesUpWaiting \/ Fails
    \/ Stop \/ Start \/ Rest

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ WF_vars(Look)
    /\ WF_vars(Write)
    /\ WF_vars(End)
    /\ WF_vars(ReadLater)
    /\ WF_vars(GivesUpWaiting)
    /\ WF_vars(Start)

-----------------------------------------------------------------------------
TypeOK ==
    /\ password \in {First} \cup Others
    /\ open \in {None} \cup Others
    /\ linked \in BOOLEAN /\ up \in BOOLEAN /\ crashed \in BOOLEAN
    /\ step \in {"off", "rests", "writes", "waits", "written", "reads", "over"}
    /\ wrote \in {None, First} \cup Others
    /\ changes \in 0..MaxChanges /\ fails \in 0..MaxFails /\ stops \in 0..MaxStops

\* The loop never takes a password of the app's for the one it wrote.
KnowsOnlyItsOwn == wrote \in {None, First}

\* No try makes Postgres start anew.
NoTryEndsPostgres == ~crashed

\* Once the app is gone, the password only ever becomes the one in `DATABASE_URL`.
OnlyTheAppTakesItAway == [][~linked /\ password' # password => password' = First]_vars

\* Once the app is gone, that password leads in again, and goes on doing so.
LeadsInOnceTheAppIsGone == <>[](~linked) => <>[](password = First)

\* So it does with the app still linked, once it leaves no transaction open and changes nothing more.
LeadsInOnceTheAppIsQuiet == <>[](open = None) => <>[](password = First)
=============================================================================
