--------------------------- MODULE ScenarioClouds ---------------------------
(***************************************************************************)
(* The cloud account a dashboard scenario connects, beside the autoscaler  *)
(* (web/dashboard/tests/steps/fixtures.ts, `noClouds`, and what it calls   *)
(* in web/dashboard/tests/scenario-clouds.ts).                             *)
(*                                                                         *)
(* The model has the scenarios of a shard run one after another in one     *)
(* team, as they did at first. Each now has a control plane of its own     *)
(* (web/dashboard/tests/anew.mjs), so no account, pass or log reaches the  *)
(* next: the model allows more than can happen, and what it claims holds.  *)
(*                                                                         *)
(* The team has one test server. An account starts with its autoscaler on; *)
(* a scenario may turn it off, a call later. A pass of the autoscaler      *)
(* comes at any time: it reads the account and the servers, and adds a     *)
(* server when none is online with room, as the test server is not once it *)
(* has been quiet a minute. It adds it at any time after, to whichever     *)
(* account the team has by then.                                           *)
(*                                                                         *)
(* A scenario may make a server in its account. The scenario removes it,   *)
(* or the clean-up at its end does, and the control plane does that in two *)
(* steps: it marks the server retired, then has the cloud destroy it. A    *)
(* pass, whether the account is on or off, finishes any server it reads as *)
(* retired, and writes so in the activity log at any time after. A         *)
(* scenario fails for what the log says the autoscaler did since it began, *)
(* but not for finishing a server the scenarios asked to be removed.       *)
(*                                                                         *)
(* Mode "correct": the test server calls in before the account is          *)
(* connected, a scenario is shorter than its minute, the account goes when *)
(* the scenario ends, and the servers removed are remembered from one      *)
(* scenario to the next. "off", as it was at first: the account is turned  *)
(* off right after it is connected, and that is all. "kept": the server    *)
(* calls in, and the account stays until the next scenario begins.         *)
(* "counted", as it was next: a scenario fails for a finished server too.  *)
(* "forgotten": each scenario knows only the servers it removed itself.    *)
(*                                                                         *)
(* A pass's two reads are one step here: they follow each other in memory, *)
(* and half a minute would have to pass between them to matter.            *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Minute,     \* how many ticks after it called in the test server is offline
    Mode

VARIABLES
    phase,      \* "between" scenarios, "begun", "connected", or "clearing" up after its steps
    account,    \* the team's account: "none", "on" or "off"
    quiet,      \* ticks since the test server called in, counted up to Minute
    server,     \* the server the scenario made: "none", "made" or "retired"
    pass,       \* "idle", "adding" a server it has decided on, "finishing" one this scenario removed, or one an
                \* "earlier" scenario did
    added,      \* whether a pass added a server to a scenario's account
    blamed      \* whether a scenario failed for a server the scenarios asked to be removed

vars == <<phase, account, quiet, server, pass, added, blamed>>

CallsIn == Mode # "off"

\* Whether a scenario that reads that the autoscaler destroyed a removed server fails for it.
Blames ==
    \/ Mode = "counted"
    \/ Mode = "forgotten" /\ pass = "earlier"

Init ==
    /\ phase = "between"
    /\ account = "none"
    /\ quiet = Minute
    /\ server = "none"
    /\ pass = "idle"
    /\ added = FALSE
    /\ blamed = FALSE

Begin ==
    /\ phase = "between"
    /\ phase' = "begun"
    /\ account' = "none"
    /\ quiet' = IF CallsIn THEN 0 ELSE quiet
    /\ UNCHANGED <<server, pass, added, blamed>>

Connect ==
    /\ phase = "begun"
    /\ phase' = "connected"
    /\ account' = "on"
    /\ UNCHANGED <<quiet, server, pass, added, blamed>>

\* A scenario that connects its account on the page leaves it on.
TurnOff ==
    /\ phase = "connected"
    /\ account' = "off"
    /\ UNCHANGED <<phase, quiet, server, pass, added, blamed>>

Make ==
    /\ phase = "connected"
    /\ server = "none"
    /\ server' = "made"
    /\ UNCHANGED <<phase, account, quiet, pass, added, blamed>>

StepsEnd ==
    /\ phase = "connected"
    /\ phase' = "clearing"
    /\ UNCHANGED <<account, quiet, server, pass, added, blamed>>

\* The first step of removing a server, by a step of the scenario or by its clean-up.
Retire ==
    /\ phase \in {"connected", "clearing"}
    /\ server = "made"
    /\ server' = "retired"
    /\ UNCHANGED <<phase, account, quiet, pass, added, blamed>>

\* The second. It succeeds too when a pass had the cloud destroy the server first.
Destroy ==
    /\ server = "retired"
    /\ server' = "none"
    /\ UNCHANGED <<phase, account, quiet, pass, added, blamed>>

End ==
    /\ phase = "clearing"
    /\ server = "none"
    /\ phase' = "between"
    /\ account' = IF Mode \in {"off", "kept"} THEN account ELSE "none"
    /\ pass' = IF pass = "finishing" THEN "earlier" ELSE pass
    /\ UNCHANGED <<quiet, server, added, blamed>>

\* Time passes, though a scenario that called in ends within the minute: Playwright gives it half of one.
Tick ==
    /\ quiet < Minute
    /\ phase # "between" /\ CallsIn => quiet + 1 < Minute
    /\ quiet' = quiet + 1
    /\ UNCHANGED <<phase, account, server, pass, added, blamed>>

Look ==
    /\ pass = "idle"
    /\ account = "on"
    /\ quiet = Minute
    /\ pass' = "adding"
    /\ UNCHANGED <<phase, account, quiet, server, added, blamed>>

Add ==
    /\ pass = "adding"
    /\ pass' = "idle"
    /\ added' = (added \/ phase \in {"connected", "clearing"})
    /\ UNCHANGED <<phase, account, quiet, server, blamed>>

LookRetired ==
    /\ pass = "idle"
    /\ account # "none"
    /\ server = "retired"
    /\ pass' = "finishing"
    /\ UNCHANGED <<phase, account, quiet, server, added, blamed>>

\* The pass has had the cloud destroy it, and writes so: a scenario that has begun by then reads it.
Finish ==
    /\ pass \in {"finishing", "earlier"}
    /\ pass' = "idle"
    /\ blamed' = (blamed \/ (phase # "between" /\ Blames))
    /\ UNCHANGED <<phase, account, quiet, server, added>>

Next ==
    \/ Begin \/ Connect \/ TurnOff \/ Make \/ StepsEnd \/ Retire \/ Destroy \/ End
    \/ Tick \/ Look \/ Add \/ LookRetired \/ Finish

Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Connect) /\ WF_vars(StepsEnd) /\ WF_vars(Retire) /\ WF_vars(Destroy) /\ WF_vars(End)
    /\ WF_vars(Add) /\ WF_vars(Finish)

-----------------------------------------------------------------------------
TypeOK ==
    /\ phase \in {"between", "begun", "connected", "clearing"}
    /\ account \in {"none", "on", "off"}
    /\ quiet \in 0..Minute
    /\ server \in {"none", "made", "retired"}
    /\ pass \in {"idle", "adding", "finishing", "earlier"}
    /\ added \in BOOLEAN
    /\ blamed \in BOOLEAN

\* A scenario's account holds the servers the scenario makes and no other.
OnlyItsOwn == ~added

\* No scenario fails because a pass finished what the scenarios asked for.
NotBlamed == ~blamed

\* Nothing here keeps a scenario waiting for the autoscaler.
Ends == phase = "begun" ~> phase = "between"
=============================================================================
