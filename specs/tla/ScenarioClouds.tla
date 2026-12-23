--------------------------- MODULE ScenarioClouds ---------------------------
(***************************************************************************)
(* The cloud account a dashboard scenario connects, beside the autoscaler  *)
(* (web/dashboard/tests/steps/fixtures.ts, `noClouds`).                    *)
(*                                                                         *)
(* The scenarios of a shard run one after another in one team, which has   *)
(* one test server. An account starts with its autoscaler on; a scenario   *)
(* may turn it off, a call later. A pass of the autoscaler comes at any    *)
(* time: it reads the account and the servers, and adds a server when none *)
(* is online with room, as the test server is not once it has been quiet a *)
(* minute. It adds it at any time after, to whichever account the team has *)
(* by then.                                                                *)
(*                                                                         *)
(* Mode "correct": the test server calls in before the account is          *)
(* connected, a scenario is shorter than its minute, and the account goes  *)
(* when the scenario ends. "off", as it was before: the account is turned  *)
(* off right after it is connected, and that is all. "kept": the server    *)
(* calls in, and the account stays until the next scenario begins.         *)
(*                                                                         *)
(* A pass's two reads are one step here: they follow each other in memory, *)
(* and half a minute would have to pass between them to matter.            *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Minute,     \* how many ticks after it called in the test server is offline
    Mode

VARIABLES
    phase,      \* "between" scenarios, "begun", or "connected"
    account,    \* the team's account: "none", "on" or "off"
    quiet,      \* ticks since the test server called in, counted up to Minute
    pass,       \* "idle", or "adding" a server it has decided on
    added       \* whether a pass added a server to a scenario's account

vars == <<phase, account, quiet, pass, added>>

CallsIn == Mode \in {"correct", "kept"}

Init ==
    /\ phase = "between"
    /\ account = "none"
    /\ quiet = Minute
    /\ pass = "idle"
    /\ added = FALSE

Begin ==
    /\ phase = "between"
    /\ phase' = "begun"
    /\ account' = "none"
    /\ quiet' = IF CallsIn THEN 0 ELSE quiet
    /\ UNCHANGED <<pass, added>>

Connect ==
    /\ phase = "begun"
    /\ phase' = "connected"
    /\ account' = "on"
    /\ UNCHANGED <<quiet, pass, added>>

\* A scenario that connects its account on the page leaves it on.
TurnOff ==
    /\ phase = "connected"
    /\ account' = "off"
    /\ UNCHANGED <<phase, quiet, pass, added>>

End ==
    /\ phase = "connected"
    /\ phase' = "between"
    /\ account' = IF Mode = "correct" THEN "none" ELSE account
    /\ UNCHANGED <<quiet, pass, added>>

\* Time passes, though a scenario that called in ends within the minute: Playwright gives it half of one.
Tick ==
    /\ quiet < Minute
    /\ phase # "between" /\ CallsIn => quiet + 1 < Minute
    /\ quiet' = quiet + 1
    /\ UNCHANGED <<phase, account, pass, added>>

Look ==
    /\ pass = "idle"
    /\ account = "on"
    /\ quiet = Minute
    /\ pass' = "adding"
    /\ UNCHANGED <<phase, account, quiet, added>>

Add ==
    /\ pass = "adding"
    /\ pass' = "idle"
    /\ added' = (added \/ phase = "connected")
    /\ UNCHANGED <<phase, account, quiet>>

Next == Begin \/ Connect \/ TurnOff \/ End \/ Tick \/ Look \/ Add

Spec == Init /\ [][Next]_vars /\ WF_vars(Connect) /\ WF_vars(End) /\ WF_vars(Add)

-----------------------------------------------------------------------------
TypeOK ==
    /\ phase \in {"between", "begun", "connected"}
    /\ account \in {"none", "on", "off"}
    /\ quiet \in 0..Minute
    /\ pass \in {"idle", "adding"}
    /\ added \in BOOLEAN

\* A scenario's account holds the servers the scenario makes and no other.
OnlyItsOwn == ~added

\* Nothing here keeps a scenario waiting for the autoscaler.
Ends == phase = "begun" ~> phase = "between"
=============================================================================
