-------------------------- MODULE ServicePassword --------------------------
(***************************************************************************)
(* The password of the role `weft` in the Postgres of one service          *)
(* (decision 2377, crates/domain/src/marketplace/postgres.rs), which every *)
(* linked project signs in as. A linked app may change that password or    *)
(* take it away, at once or in a transaction it leaves open. An unlink     *)
(* lets it open no other session, and ends none: Postgres goes on with a   *)
(* statement whose client is gone, and that may change the password again  *)
(* and again, or keep a transaction open for ever. Beside Postgres a loop  *)
(* sets the password back to the one in `DATABASE_URL`.                    *)
(*                                                                         *)
(* A try of the loop looks whether what Postgres keeps is still what the   *)
(* loop itself wrote last. If not, it ends the app's sessions, writes the  *)
(* password in a transaction of its own, and reads what Postgres then      *)
(* keeps before that ends. The first try after a start ends no session: it *)
(* knows of nothing it wrote, so nothing says that an app changed it. A    *)
(* write waits for a transaction that has the role's row; it fails where   *)
(* that one commits, and goes through where that one is undone. A try may  *)
(* also fail by itself, as where its connection is cut off (the server of  *)
(* the first start is stopped, say), or be told that it did once it had    *)
(* been committed. That says nothing of the app; a try that had to wait    *)
(* for its transaction does, and the next one ends its sessions.           *)
(* The service stops and starts, which ends all sessions, and the loop has *)
(* then forgotten what it wrote.                                           *)
(*                                                                         *)
(* Naive picks a broken service, for the must-fail configs:                *)
(*   "start"   sets the password back only at a start of the service;      *)
(*   "later"   reads what Postgres keeps after its transaction has ended;  *)
(*   "ends"    goes on with no other try once one has failed;              *)
(*   "exits"   lets the failure of a try out of the loop, whose parent is  *)
(*             Postgres: it takes that for a crash of its own;             *)
(*   "spares"  ends no session of the app's;                               *)
(*   "forgets" takes a try after a first one that had to wait for a first  *)
(*             one;                                                        *)
(*   "blames"  holds every try that failed against the app.                *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    MaxFails,       \* how often a try fails by itself
    MaxStops,       \* how often the service stops
    Naive           \* "none", or one of the broken ones above

VARIABLES
    password,   \* what Postgres keeps, as every new session sees it
    open,       \* what the app's open transaction would make of it, or None
    linked,     \* the app may reach the service
    inside,     \* the app has a session, whether its end of it is still there or not
    up,         \* Postgres runs
    step,       \* where the loop is
    wrote,      \* what the loop knows Postgres kept once it had written, None, or Again
    acted,      \* the app changed the password, or began to, since the service started or the loop last wrote
    crashed,    \* a try made Postgres start anew
    fails, stops

vars == <<password, open, linked, inside, up, step, wrote, acted, crashed, fails, stops>>

None == "none"
Again == "again"        \* nothing is known to be written, and the app was in the way of a try
First == "first"        \* the password in `DATABASE_URL`
Others == {"theirs", "taken away"}

Init ==
    /\ password = First
    /\ open = None
    /\ linked = TRUE
    /\ inside = FALSE
    /\ up = TRUE
    /\ step = "rests"
    /\ wrote = None
    /\ acted = FALSE
    /\ crashed = FALSE
    /\ fails = 0
    /\ stops = 0

-----------------------------------------------------------------------------
\* The app. It gets the role's row only while no other transaction has it.
SignIn ==
    /\ linked /\ up /\ ~inside
    /\ inside' = TRUE
    /\ UNCHANGED <<password, open, linked, up, step, wrote, acted, crashed, fails, stops>>

MayChange == inside /\ open = None /\ step # "written"

Change(to) ==
    /\ MayChange
    /\ password' = to
    /\ acted' = TRUE
    /\ UNCHANGED <<open, linked, inside, up, step, wrote, crashed, fails, stops>>

Begin(to) ==
    /\ MayChange
    /\ open' = to
    /\ acted' = TRUE
    /\ UNCHANGED <<password, linked, inside, up, step, wrote, crashed, fails, stops>>

\* What the loop knows once a try has failed that had to wait for the app.
AfterWaiting == IF wrote = None /\ Naive # "forgets" THEN Again ELSE wrote

\* A try that failed leaves the loop with nothing to do but to look again.
Over == IF Naive = "ends" THEN "over" ELSE "rests"

\* A write that waited for this fails: the row is no longer the one it found.
Commit ==
    /\ open # None
    /\ password' = open
    /\ open' = None
    /\ step' = IF step = "waits" THEN Over ELSE step
    /\ wrote' = IF step = "waits" THEN AfterWaiting ELSE wrote
    /\ crashed' = (crashed \/ (step = "waits" /\ Naive = "exits"))
    /\ UNCHANGED <<linked, inside, up, acted, fails, stops>>

\* A write that waited for this goes through.
Undone ==
    /\ open' = None
    /\ step' = IF step = "waits" THEN "written" ELSE step

RollBack ==
    /\ open # None
    /\ Undone
    /\ UNCHANGED <<password, linked, inside, up, wrote, acted, crashed, fails, stops>>

\* Its session ends by itself. Nothing says that it ever does.
SignOut ==
    /\ inside
    /\ inside' = FALSE
    /\ Undone
    /\ UNCHANGED <<password, linked, up, wrote, acted, crashed, fails, stops>>

\* What it runs inside Postgres goes on.
Unlink ==
    /\ linked
    /\ linked' = FALSE
    /\ UNCHANGED <<password, open, inside, up, step, wrote, acted, crashed, fails, stops>>

-----------------------------------------------------------------------------
\* The loop.
Look ==
    /\ up
    /\ step = "rests"
    /\ password # wrote
    /\ Naive = "start" => wrote = None
    /\ step' = IF wrote = None \/ Naive = "spares" THEN "writes" ELSE "ends"
    /\ UNCHANGED <<password, open, linked, inside, up, wrote, acted, crashed, fails, stops>>

\* An app that is still linked may be back before the write.
EndSessions ==
    /\ step = "ends"
    /\ inside' = FALSE
    /\ open' = None
    /\ step' = "writes"
    /\ UNCHANGED <<password, linked, up, wrote, acted, crashed, fails, stops>>

\* The app may have changed the password since the look: this writes over what is there by then.
Write ==
    /\ step = "writes"
    /\ step' = IF open = None THEN "written" ELSE "waits"
    /\ UNCHANGED <<password, open, linked, inside, up, wrote, acted, crashed, fails, stops>>

\* The transaction ends, and with it what the loop read in it is what it knows.
End ==
    /\ step = "written"
    /\ password' = First
    /\ IF Naive = "later"
       THEN step' = "reads" /\ UNCHANGED wrote
       ELSE step' = "rests" /\ wrote' = First
    /\ acted' = FALSE
    /\ UNCHANGED <<open, linked, inside, up, crashed, fails, stops>>

ReadLater ==
    /\ step = "reads"
    /\ wrote' = password
    /\ step' = "rests"
    /\ UNCHANGED <<password, open, linked, inside, up, acted, crashed, fails, stops>>

Failed ==
    /\ step' = Over
    /\ crashed' = (crashed \/ Naive = "exits")
    /\ UNCHANGED <<open, linked, inside, up, acted, stops>>

\* A write waits only so long.
GivesUpWaiting ==
    /\ step = "waits"
    /\ Failed
    /\ wrote' = AfterWaiting
    /\ UNCHANGED <<password, fails>>

\* A try fails by itself, as where its connection is cut off: that says nothing of the app. One that had written may have
\* been committed all the same.
Fails ==
    /\ step \in {"ends", "writes", "waits", "written"}
    /\ fails < MaxFails
    /\ fails' = fails + 1
    /\ password' \in IF step = "written" THEN {password, First} ELSE {password}
    /\ Failed
    /\ wrote' = IF Naive = "blames" THEN AfterWaiting ELSE wrote

-----------------------------------------------------------------------------
Stop ==
    /\ up
    /\ stops < MaxStops
    /\ stops' = stops + 1
    /\ up' = FALSE
    /\ inside' = FALSE
    /\ open' = None
    /\ step' = "off"
    /\ wrote' = None
    /\ acted' = FALSE
    /\ UNCHANGED <<password, linked, crashed, fails>>

Start ==
    /\ ~up
    /\ up' = TRUE
    /\ step' = "rests"
    /\ UNCHANGED <<password, open, linked, inside, wrote, acted, crashed, fails, stops>>

\* Nothing is left to do but to look again.
Rest == up /\ step = "rests" /\ password = wrote /\ UNCHANGED vars

Next ==
    \/ \E to \in Others : Change(to) \/ Begin(to)
    \/ SignIn \/ SignOut \/ Commit \/ RollBack \/ Unlink
    \/ Look \/ EndSessions \/ Write \/ End \/ ReadLater \/ GivesUpWaiting \/ Fails
    \/ Stop \/ Start \/ Rest

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ WF_vars(Look)
    /\ WF_vars(EndSessions)
    /\ WF_vars(Write)
    /\ WF_vars(End)
    /\ WF_vars(ReadLater)
    /\ WF_vars(GivesUpWaiting)
    /\ WF_vars(Start)

-----------------------------------------------------------------------------
TypeOK ==
    /\ password \in {First} \cup Others
    /\ open \in {None} \cup Others
    /\ linked \in BOOLEAN /\ inside \in BOOLEAN /\ up \in BOOLEAN
    /\ acted \in BOOLEAN /\ crashed \in BOOLEAN
    /\ step \in {"off", "rests", "ends", "writes", "waits", "written", "reads", "over"}
    /\ wrote \in {None, Again, First} \cup Others
    /\ fails \in 0..MaxFails /\ stops \in 0..MaxStops

\* The loop never takes a password of the app's for the one it wrote.
KnowsOnlyItsOwn == wrote \in {None, Again, First}

\* The loop ends sessions for what the app did, and for nothing else.
EndsNoneForNothing == step = "ends" => acted

\* No try makes Postgres start anew.
NoTryEndsPostgres == ~crashed

\* While the app has no session, the password only ever becomes the one in `DATABASE_URL`.
OnlyTheAppTakesItAway == [][~inside /\ password' # password => password' = First]_vars

\* Once the app is unlinked, that password leads in again, and goes on doing so, whatever the app left running.
LeadsInOnceTheAppIsGone == <>[](~linked) => <>[](password = First)

\* So it does with the app still linked, once it begins and commits no change more, even with a transaction left open.
AppActs == Commit \/ \E to \in Others : Change(to) \/ Begin(to)
LeadsInOnceTheAppIsQuiet == <>[][~AppActs]_vars => <>[](password = First)
=============================================================================
