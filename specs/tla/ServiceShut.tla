---------------------------- MODULE ServiceShut ----------------------------
(***************************************************************************)
(* What a linked app may do to the database of one service, or to the role *)
(* `weft` every linked project signs in as, that keeps the others out or   *)
(* spoils their sessions, and what undoes it (decision 2379,               *)
(* crates/domain/src/marketplace/postgres.rs). The password is             *)
(* ServicePassword.tla's; the loop is the same one.                        *)
(*                                                                         *)
(* `wrong` holds what the app has done: "allow" (ALLOW_CONNECTIONS false), *)
(* "limit" (a connection limit, or no right to connect) and two settings.  *)
(* A session has the settings there are when it begins, and Postgres lists *)
(* it a moment later. A try of the loop looks what is wrong; ends the      *)
(* sessions there are, where it knows that an app was at work since it     *)
(* last wrote; undoes what it found, in one transaction; and ends the      *)
(* sessions there are then, where a setting was among it. What an app      *)
(* holds in a transaction it left open may keep it waiting.                *)
(*                                                                         *)
(* A restore shuts the database with ALLOW_CONNECTIONS false as well, to   *)
(* put the new one in its place while nobody is in. It is killed at any    *)
(* moment, and Postgres then still ends the statement it was at. A try and *)
(* a restore each hold one lock, on a file no app reaches, which the       *)
(* kernel lets go with the last process that has it. A try that does not   *)
(* get it is none; a restore waits for it.                                 *)
(*                                                                         *)
(* Naive picks a broken service, for the must-fail configs:                *)
(*   "opens"   asks for no lock;                                           *)
(*   "asks"    looks whether a restore runs as a try begins, and holds     *)
(*             nothing against one that begins after that;                  *)
(*   "marks"   goes by a mark that a restore takes away at its end;        *)
(*   "named"   takes an app's session for a restore, as by its name;       *)
(*   "before"  ends the sessions before it undoes a setting, not after;    *)
(*   "listed"  ends only the sessions that Postgres lists;                 *)
(*   "forgets" does not know after a try that was cut off that it had a    *)
(*             setting to take away;                                       *)
(*   "blames"  ends the sessions in every try.                             *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    MaxFails,       \* how often a try is cut off
    MaxStops,       \* how often the service stops
    MaxRestores,    \* how many restores there are
    Naive           \* "none", or one of the broken ones above

VARIABLES
    wrong,      \* what the app has done, as every new session meets it
    held,       \* what its open transaction would add, or {}
    linked,     \* the app may reach the service
    inside,     \* the app has a session, whether its end of it is still there or not
    other,      \* another project's session: "out", "starts" (not listed yet) or "in"
    has,        \* that session has a setting of the app's
    up,         \* Postgres runs
    step,       \* where the loop is
    found,      \* what this try undoes, {} between two
    knows,      \* None, Again or Wrote: what the loop knows of its last try
    acted,      \* something came, of the app's or a killed restore's, since the loop last wrote, or was there at a start
    restore,    \* "none", "reads" (fills the new database) or "alone" (the old one is shut)
    marked,     \* the mark of "marks"
    late,       \* Postgres still runs the statement of a killed restore that shuts the database
    fails, stops, restores

loop == <<step, found, knows>>
app == <<held, linked, inside>>
theirs == <<other, has>>
restoring == <<restore, marked, late, restores>>
vars == <<wrong, app, theirs, up, loop, acted, restoring, fails, stops>>

None == "none"
Again == "again"        \* an app was in the way of a try, or had set what a try was to take away
Wrote == "wrote"
Settings == {"one", "another"}
Wrongs == {"allow", "limit"} \cup Settings

Init ==
    /\ wrong = {} /\ held = {}
    /\ linked = TRUE /\ inside = FALSE
    /\ other = "out" /\ has = FALSE
    /\ up = TRUE
    /\ step = "rests" /\ found = {} /\ knows = None
    /\ acted = FALSE
    /\ restore = "none" /\ marked = FALSE /\ late = FALSE
    /\ fails = 0 /\ stops = 0 /\ restores = 0

-----------------------------------------------------------------------------
\* The app. What runs a restore keeps new sessions out; one that is in goes on until the restore shuts the database. It
\* signs in to another database where its own is shut.
SignIn ==
    /\ linked /\ up /\ ~inside /\ restore = "none"
    /\ inside' = TRUE
    /\ UNCHANGED <<wrong, held, linked, theirs, up, loop, acted, restoring, fails, stops>>

MayChange == inside /\ held = {} /\ step # "written"

Change(what) ==
    /\ MayChange
    /\ wrong' = wrong \cup {what}
    /\ acted' = TRUE
    /\ UNCHANGED <<app, theirs, up, loop, restoring, fails, stops>>

Begin(what) ==
    /\ MayChange
    /\ held' = {what}
    /\ acted' = TRUE
    /\ UNCHANGED <<wrong, linked, inside, theirs, up, loop, restoring, fails, stops>>

AfterWaiting == IF knows = None THEN Again ELSE knows

\* A write that waited for this fails: the row is no longer the one it found.
Commit ==
    /\ held # {}
    /\ wrong' = wrong \cup held
    /\ held' = {}
    /\ step' = IF step = "waits" THEN "rests" ELSE step
    /\ knows' = IF step = "waits" THEN AfterWaiting ELSE knows
    /\ found' = IF step = "waits" THEN {} ELSE found
    /\ UNCHANGED <<linked, inside, theirs, up, acted, restoring, fails, stops>>

\* A write that waited for this goes through.
Undone ==
    /\ held' = {}
    /\ step' = IF step = "waits" THEN "written" ELSE step

RollBack ==
    /\ held # {}
    /\ Undone
    /\ UNCHANGED <<wrong, linked, inside, theirs, up, found, knows, acted, restoring, fails, stops>>

\* What it runs inside Postgres goes on.
Unlink ==
    /\ linked
    /\ linked' = FALSE
    /\ UNCHANGED <<wrong, held, inside, theirs, up, loop, acted, restoring, fails, stops>>

-----------------------------------------------------------------------------
\* Another linked project.
Starts ==
    /\ up /\ other = "out" /\ wrong \cap {"allow", "limit"} = {}
    /\ other' = "starts"
    /\ has' = (wrong \cap Settings # {})
    /\ UNCHANGED <<wrong, app, up, loop, acted, restoring, fails, stops>>

IsListed ==
    /\ other = "starts"
    /\ other' = "in"
    /\ UNCHANGED <<wrong, app, has, up, loop, acted, restoring, fails, stops>>

Leaves ==
    /\ other = "in"
    /\ other' = "out" /\ has' = FALSE
    /\ UNCHANGED <<wrong, app, up, loop, acted, restoring, fails, stops>>

-----------------------------------------------------------------------------
\* The loop.
KeptOut ==
    CASE Naive = "opens" -> FALSE
      [] Naive = "marks" -> marked
      [] Naive = "named" -> restore # "none" \/ inside
      [] OTHER -> restore # "none"

Look ==
    /\ up /\ step = "rests" /\ ~KeptOut
    /\ wrong # {} \/ knows # Wrote
    /\ found' = wrong
    /\ knows' = IF wrong \cap Settings # {} /\ Naive # "forgets" THEN Again ELSE knows
    /\ step' = IF knows = None /\ Naive # "blames" THEN "writes" ELSE "ends"
    /\ UNCHANGED <<wrong, app, theirs, up, acted, restoring, fails, stops>>

EndsAll ==
    /\ inside' = FALSE
    /\ IF Naive = "listed" /\ other = "starts"
       THEN UNCHANGED theirs
       ELSE other' = "out" /\ has' = FALSE

EndBefore ==
    /\ step = "ends"
    /\ EndsAll
    /\ held' = {}
    /\ step' = "writes"
    /\ UNCHANGED <<wrong, linked, up, found, knows, acted, restoring, fails, stops>>

\* Whether the app's transaction has a row this one writes is left open.
Write ==
    /\ step = "writes"
    /\ step' \in IF held = {} THEN {"written"} ELSE {"written", "waits"}
    /\ UNCHANGED <<wrong, app, theirs, up, found, knows, acted, restoring, fails, stops>>

\* What came since the look stays, for the next one.
End ==
    /\ step = "written"
    /\ wrong' = wrong \ found
    /\ IF found \cap Settings # {} /\ Naive # "before"
       THEN step' = "ends after" /\ UNCHANGED <<knows, acted>>
       ELSE step' = "rests" /\ knows' = Wrote /\ acted' = (wrong' # {} \/ held # {})
    /\ found' = {}
    /\ UNCHANGED <<app, theirs, up, restoring, fails, stops>>

EndAfter ==
    /\ step = "ends after"
    /\ EndsAll
    /\ held' = {}
    /\ step' = "rests"
    /\ knows' = Wrote
    /\ acted' = (wrong # {})
    /\ UNCHANGED <<wrong, linked, up, found, restoring, fails, stops>>

GivesUpWaiting ==
    /\ step = "waits"
    /\ step' = "rests"
    /\ knows' = AfterWaiting
    /\ found' = {}
    /\ UNCHANGED <<wrong, app, theirs, up, acted, restoring, fails, stops>>

\* A try is cut off. One that had written may have been committed all the same.
Fails ==
    /\ step \in {"ends", "writes", "waits", "written", "ends after"}
    /\ fails < MaxFails
    /\ fails' = fails + 1
    /\ wrong' \in IF step = "written" THEN {wrong, wrong \ found} ELSE {wrong}
    /\ step' = "rests" /\ found' = {}
    /\ UNCHANGED <<app, theirs, up, knows, acted, restoring, stops>>

-----------------------------------------------------------------------------
\* A restore. It has the lock from its first step to its last, and first opens what a killed one left shut.
Restore ==
    /\ up /\ restore = "none" /\ restores < MaxRestores
    /\ Naive \in {"opens", "asks"} \/ step = "rests"
    /\ restore' = "reads" /\ marked' = (Naive = "marks")
    /\ restores' = restores + 1
    /\ late' = FALSE
    /\ wrong' = wrong \ {"allow"}
    /\ UNCHANGED <<app, theirs, up, loop, acted, fails, stops>>

Shut ==
    /\ restore = "reads"
    /\ restore' = "alone"
    /\ wrong' = wrong \cup {"allow"}
    /\ inside' = FALSE /\ held' = {}
    /\ other' = "out" /\ has' = FALSE
    /\ step' = IF step = "waits" THEN "written" ELSE step
    /\ UNCHANGED <<linked, up, found, knows, acted, marked, late, restores, fails, stops>>

\* The new database has what was set for the old one, and lets in who may.
InPlace ==
    /\ restore = "alone"
    /\ restore' = "none" /\ marked' = FALSE
    /\ wrong' = wrong \ {"allow"}
    /\ UNCHANGED <<app, theirs, up, loop, acted, late, restores, fails, stops>>

Killed ==
    /\ restore # "none"
    /\ restore' = "none"
    /\ late' \in {FALSE, restore = "reads"}
    /\ acted' = TRUE
    /\ UNCHANGED <<wrong, app, theirs, up, loop, marked, restores, fails, stops>>

ShutsLate ==
    /\ late
    /\ late' = FALSE
    /\ wrong' = wrong \cup {"allow"}
    /\ acted' = TRUE
    /\ UNCHANGED <<app, theirs, up, loop, restore, marked, restores, fails, stops>>

-----------------------------------------------------------------------------
Stop ==
    /\ up /\ stops < MaxStops
    /\ stops' = stops + 1
    /\ up' = FALSE
    /\ inside' = FALSE /\ held' = {}
    /\ other' = "out" /\ has' = FALSE
    /\ step' = "off" /\ found' = {} /\ knows' = None
    /\ acted' = (wrong # {})
    /\ restore' = "none" /\ late' = FALSE
    /\ UNCHANGED <<wrong, linked, marked, restores, fails>>

Start ==
    /\ ~up
    /\ up' = TRUE
    /\ step' = "rests"
    /\ UNCHANGED <<wrong, app, theirs, found, knows, acted, restoring, fails, stops>>

\* Nothing is left to do but to look again.
Rest == up /\ step = "rests" /\ wrong = {} /\ knows = Wrote /\ UNCHANGED vars

AppActs == Commit \/ \E what \in Wrongs : Change(what) \/ Begin(what)

Next ==
    \/ AppActs \/ SignIn \/ RollBack \/ Unlink
    \/ Starts \/ IsListed \/ Leaves
    \/ Look \/ EndBefore \/ Write \/ End \/ EndAfter \/ GivesUpWaiting \/ Fails
    \/ Restore \/ Shut \/ InPlace \/ Killed \/ ShutsLate
    \/ Stop \/ Start \/ Rest

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ WF_vars(Look) /\ WF_vars(EndBefore) /\ WF_vars(Write) /\ WF_vars(End) /\ WF_vars(EndAfter)
    /\ WF_vars(GivesUpWaiting)
    /\ WF_vars(IsListed)
    /\ WF_vars(Shut) /\ WF_vars(InPlace) /\ WF_vars(ShutsLate)
    /\ WF_vars(Start)

-----------------------------------------------------------------------------
TypeOK ==
    /\ wrong \subseteq Wrongs /\ held \subseteq Wrongs /\ found \subseteq Wrongs
    /\ linked \in BOOLEAN /\ inside \in BOOLEAN /\ up \in BOOLEAN
    /\ has \in BOOLEAN /\ acted \in BOOLEAN /\ marked \in BOOLEAN /\ late \in BOOLEAN
    /\ other \in {"out", "starts", "in"}
    /\ step \in {"off", "rests", "ends", "writes", "waits", "written", "ends after"}
    /\ knows \in {None, Again, Wrote}
    /\ restore \in {"none", "reads", "alone"}
    /\ fails \in 0..MaxFails /\ stops \in 0..MaxStops /\ restores \in 0..MaxRestores

\* From when a restore has shut the database until the new one is in its place, it is shut and nobody is in.
NobodyInBeforeItIsInPlace == restore = "alone" => "allow" \in wrong /\ other = "out"

\* While a restore runs, no try does.
NothingSetBackDuringARestore == restore # "none" => step \in {"rests", "off"}

\* The loop ends sessions for what was done to the database or the role, and for nothing else.
EndsNoneForNothing == step \in {"ends", "ends after"} => acted

\* Nothing the app did stays, and no session goes on with a setting of the app's.
Whole == wrong = {} /\ ~has

\* So it is once the app is unlinked, whatever it left running and whatever became of a restore.
WholeOnceTheAppIsGone == <>[](~linked) => <>[]Whole

\* So it is with the app still linked, once it begins and commits no change more.
WholeOnceTheAppIsQuiet == <>[][~AppActs]_vars => <>[]Whole
=============================================================================
