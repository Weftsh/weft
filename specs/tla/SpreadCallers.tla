--------------------------- MODULE SpreadCallers ---------------------------
(***************************************************************************)
(* Which server a router believes about which app called, in a private     *)
(* network (decision 0167), while the app that calls spreads (decision     *)
(* 0178) and moves (decision 0071). `SpreadMoves.tla` is the same of       *)
(* visitors.                                                               *)
(*                                                                         *)
(* An app calls from every server that runs it: its home, C where it       *)
(* spreads, and, through a move between A and B, the server it leaves      *)
(* until the last of it has stopped there. D runs a preview of the same    *)
(* project and nothing of its production. The app they call is on a fifth  *)
(* server, whose router, R, takes the call by the table it read last: only *)
(* from a server that table says may run the app the call names.           *)
(*                                                                         *)
(* A table is built in three reads: where the app spreads, where it is     *)
(* placed, then its moves. A step may land between any two.                *)
(*                                                                         *)
(* Mode "correct" believes the home, both ends of a move from its booking  *)
(* until it is over, and each spread in any phase. "home": the home alone, *)
(* as it was until 24 December 2026. "serving": a spread only while it     *)
(* serves. "switch": a move's new server from the switch on. "forgets":    *)
(* its old one until the switch. "project": a spread's server about every  *)
(* app of the project. "team": any server of the team about any app.       *)
(* "placements": as "correct", with the placement read before the spreads. *)
(*                                                                         *)
(* Taken for given: R is never two steps behind. The app starts on a       *)
(* server that spreads or takes it only once that server has its build,    *)
(* long after R was told, and a move is over, or a spread gone, ten        *)
(* minutes after the last visitor was sent there. The autoscaler waits     *)
(* minutes between two spreads, so C has stopped the last one's copy.      *)
(*                                                                         *)
(* Left out: whether R lists the sender's key, which goes by the same list *)
(* of servers as whom it believes; which network lets the call in; and an  *)
(* app a failover starts on a server that ran none of it.                  *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS A, B, C, D, None, Mode

VARIABLES
    home,       \* where production is placed
    stage,      \* its move: "none", "booked" (staged too), "switched"
    to,         \* the server it moves to, from the other of A and B; None while it does not move
    spread,     \* its spread on C, by phase
    dead,       \* the server that failed, or None
    up,         \* the servers a process of production runs on
    building,   \* the table being built: how far, and what was read so far
    table,      \* what R last read
    by, app,    \* the server a call is on the way from, or None, and the app it names
    owed,       \* that server has been one the store has run the app since the call was sent
    end         \* how the last call ended

placed == <<home, stage, to, spread, dead>>
call == <<by, app, owed, end>>
vars == <<home, stage, to, spread, dead, up, building, table, by, app, owed, end>>

Servers == {A, B, C, D}
Now == [home |-> home, stage |-> stage, to |-> to, spread |-> spread]
Current == table = Now

Init ==
    /\ home = A /\ stage = "none" /\ to = None /\ spread = "none" /\ dead = None
    /\ up = {A} /\ building = [read |-> 0, table |-> Now] /\ table = Now
    /\ by = None /\ app = "production" /\ owed = FALSE /\ end = "none"

(* ------------------------------ R's part --------------------------------- *)

Ends(t) == IF t.stage = "none" THEN {} ELSE {A, B}

OfSpread(t) ==
    IF t.spread = "none" \/ (Mode = "serving" /\ t.spread # "serving") THEN {} ELSE {C}

OfMove(t) ==
    IF (Mode = "switch" /\ t.stage = "booked") \/ (Mode = "forgets" /\ t.stage = "switched") THEN {} ELSE Ends(t)

\* The servers a router believes about `which` app of the project, by table `t`.
Believed(t, which) ==
    CASE Mode = "team" -> Servers
      [] Mode = "home" -> IF which = "production" THEN {t.home} ELSE {D}
      [] which = "preview" -> {D} \cup (IF Mode = "project" THEN OfSpread(t) ELSE {})
      [] OTHER -> {t.home} \cup OfMove(t) \cup OfSpread(t)

(* ------------------------------ the store -------------------------------- *)

\* The servers the store has run production, or that are still to stop it.
Runs(h, s, p) == {h} \cup (IF s = "switched" THEN {A, B} ELSE {}) \cup (IF p = "none" THEN {} ELSE {C})
Held == Runs(home, stage, spread)

\* A call on its way is owed an answer for as long as the store has its server run the app.
Holds == owed' = (owed /\ (app = "preview" \/ by \in Runs(home', stage', spread')))
Apart == UNCHANGED <<up, building, table, by, app, end>>

Spread ==
    /\ spread = "none" /\ home # C /\ dead = None /\ C \notin up /\ spread' = "starting"
    /\ UNCHANGED <<home, stage, to, dead>> /\ Holds /\ Apart

Serve ==
    /\ spread = "starting" /\ C \in up /\ spread' = "serving"
    /\ UNCHANGED <<home, stage, to, dead>> /\ Holds /\ Apart

\* One that serves leaves; one still starting is gone at once.
EndSpread ==
    /\ spread \in {"starting", "serving"} /\ spread' = (IF spread = "serving" THEN "leaving" ELSE "none")
    /\ UNCHANGED <<home, stage, to, dead>> /\ Holds /\ Apart

Gone ==
    /\ spread = "leaving" /\ Current /\ by # C /\ spread' = "none"
    /\ UNCHANGED <<home, stage, to, dead>> /\ Holds /\ Apart

Book ==
    /\ stage = "none" /\ home # C /\ dead = None
    /\ stage' = "booked" /\ to' = (IF home = A THEN B ELSE A)
    /\ UNCHANGED <<home, spread, dead>> /\ Holds /\ Apart

Cancel ==
    /\ stage = "booked" /\ stage' = "none" /\ to' = None
    /\ UNCHANGED <<home, spread, dead>> /\ Holds /\ Apart

\* R has heard of the move by now: a build was brought to the new server since it was booked.
Switch ==
    /\ stage = "booked" /\ table.stage # "none" /\ stage' = "switched" /\ home' = to
    /\ UNCHANGED <<to, spread, dead>> /\ Holds /\ Apart

Over ==
    /\ stage = "switched" /\ Current /\ up \cap {A, B} \subseteq {to} /\ by \notin {A, B} \ {to}
    /\ stage' = "none" /\ to' = None /\ UNCHANGED <<home, spread, dead>> /\ Holds /\ Apart

\* The home fails, and the failover makes the spread that serves the home, in one step, ending a switched move onto it.
Fail ==
    /\ stage \in {"none", "switched"} /\ spread = "serving" /\ dead = None
    /\ dead' = home /\ home' = C /\ spread' = "none" /\ stage' = "none" /\ to' = None
    /\ Holds /\ Apart

(* ----------------------------- the servers ------------------------------- *)

\* The app comes up on its home, or where it spreads, once R has read of that server.
Starts(s) ==
    /\ s \notin up /\ s # dead /\ s \in {home} \cup (IF spread = "none" THEN {} ELSE {C})
    /\ \/ table.home = s
       \/ s \in Ends(table)
       \/ s = C /\ table.spread # "none" /\ building.table.spread # "none"
    /\ up' = up \cup {s} /\ UNCHANGED <<placed, building, table, call>>

Stops(s) ==
    /\ s \in up /\ (s = dead \/ s \notin {home} \cup (IF spread = "none" THEN {} ELSE {C}))
    /\ up' = up \ {s} /\ UNCHANGED <<placed, building, table, call>>

(* ------------------------------ the table -------------------------------- *)

Second == IF Mode = "placements" THEN "spread" ELSE "home"

\* Its three reads, in order: `building.table` holds what each found, and R has it with the last.
Reads ==
    /\ \/ building.read = 0 /\ ~Current
          /\ building' = [read |-> 1, table |-> IF Second = "home" THEN [table EXCEPT !.spread = spread]
                                                                  ELSE [table EXCEPT !.home = home]]
          /\ UNCHANGED table
       \/ building.read = 1
          /\ building' = [read |-> 2, table |-> IF Second = "home" THEN [building.table EXCEPT !.home = home]
                                                                  ELSE [building.table EXCEPT !.spread = spread]]
          /\ UNCHANGED table
       \/ building.read = 2
          /\ table' = [building.table EXCEPT !.stage = stage, !.to = to]
          /\ building' = [read |-> 0, table |-> table']
    /\ UNCHANGED <<placed, up, call>>

(* -------------------------------- a call --------------------------------- *)

Calls(s, which) ==
    /\ by = None /\ s # dead /\ s \in (IF which = "production" THEN up ELSE {D})
    /\ by' = s /\ app' = which /\ owed' = (which = "preview" \/ s \in Held) /\ end' = "none"
    /\ UNCHANGED <<placed, up, building, table>>

Arrives ==
    /\ by # None
    /\ end' = (IF by \in Believed(table, app) THEN "answered" ELSE IF owed THEN "refused" ELSE "late")
    /\ by' = None /\ app' = "production" /\ owed' = FALSE
    /\ UNCHANGED <<placed, up, building, table>>

Next ==
    \/ Spread \/ Serve \/ EndSpread \/ Gone
    \/ Book \/ Cancel \/ Switch \/ Over \/ Fail
    \/ Reads \/ Arrives
    \/ \E s \in Servers : Starts(s) \/ Stops(s) \/ Calls(s, "production") \/ Calls(s, "preview")

Spec == Init /\ [][Next]_vars /\ WF_vars(Arrives)

(* -------------------------------- claims --------------------------------- *)

TypeOK ==
    /\ home \in {A, B, C} /\ to \in {A, B, None} /\ stage \in {"none", "booked", "switched"}
    /\ spread \in {"none", "starting", "serving", "leaving"} /\ dead \in {A, B, None} /\ up \subseteq {A, B, C}
    /\ building.read \in 0..2 /\ by \in Servers \cup {None} /\ app \in {"production", "preview"} /\ owed \in BOOLEAN

\* No call is refused that comes from a server the store has run the app all along.
NoneRefused == end # "refused"

\* A table that is up to date believes a server only of an app it runs, or that is on its way there.
OnlyWhereItRuns ==
    Current => /\ Believed(table, "production") \subseteq Held \cup Ends(Now)
               /\ Believed(table, "preview") = {D}

\* Every call is answered or refused.
EveryCallEnds == by # None ~> by = None

=============================================================================
