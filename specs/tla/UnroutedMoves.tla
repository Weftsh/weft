--------------------------- MODULE UnroutedMoves ---------------------------
(***************************************************************************)
(* Every move ends, whatever the agents never say (decision 0071;          *)
(* crates/application/src/unrouted_moves.rs, moving.rs). Moves.tla has the *)
(* steps of a move whose app both agents see, and takes for granted that   *)
(* each is reported. Here nothing is: an app is known to an agent only     *)
(* while a routing table names it, and an app with no build that worked, or*)
(* one the operator took down, is in none; and an app that never starts on *)
(* the target is never reported running.                                   *)
(*                                                                         *)
(* One app placed on A, which a person drains until it is empty. It may be *)
(* building its first build on A, be taken down and put back, and come from*)
(* a folder whose only build is where it was made (the team has no bucket).*)
(* The moves loop runs much more often than a deadline passes, and agents  *)
(* call in much more often too: a deadline is taken only when nobody has   *)
(* another step to take.                                                   *)
(*                                                                         *)
(*   Carried   the loop takes a move no agent sees through its steps       *)
(*   Started   a move whose app is never reported running starts all the   *)
(*             same once it has waited its time                            *)
(*   Heeds     what the loop waits for or refuses first: "all", or nothing *)
(*             of a build under way ("not-builds"), or of an app's only    *)
(*             build ("not-only")                                          *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS MaxFlips, Carried, Started, Heeds

ASSUME Heeds \in {"all", "not-builds", "not-only"}

VARIABLES
    phase,      \* the newest move's phase, as in Moves.tla
    place,      \* the server the app is placed on
    drains,     \* A is draining
    building,   \* a build of it is under way on A
    built,      \* a build of it worked, and is on A
    down,       \* the operator took it down
    folder,     \* it came from a folder, and no bucket keeps its builds
    starts,     \* its process starts on B
    flips       \* how often it was taken down or put back

vars == <<phase, place, drains, building, built, down, folder, starts, flips>>

InFlight == {"booked", "staged", "switched", "started"}
HoldsRoom == {"booked", "staged"}

\* Whether a routing table names it, so that the agents see its move.
Routed == built /\ ~down
\* Its build cannot be had anywhere else.
OnlyHere == built /\ folder

Init ==
    /\ phase = "none" /\ place = "A" /\ drains = TRUE /\ flips = 0
    /\ building \in BOOLEAN /\ built \in BOOLEAN /\ down \in BOOLEAN
    /\ folder \in BOOLEAN /\ starts \in BOOLEAN

Same == UNCHANGED <<building, built, down, folder, starts, flips>>

(* ---- the moves loop ---- *)

Book ==
    /\ drains /\ place = "A" /\ phase \notin InFlight
    /\ phase' = "booked"
    /\ UNCHANGED <<place, drains>> /\ Same

\* Nothing of it runs anywhere, so there is nothing to stage, stop or start.
Carry ==
    /\ Carried /\ ~Routed /\ phase \in InFlight
    /\ Heeds = "not-builds" \/ ~building
    /\ phase \in HoldsRoom => (Heeds = "not-only" \/ ~OnlyHere)
    /\ phase' = "done" /\ place' = "B"
    /\ UNCHANGED drains /\ Same

\* As the target's agent does with a routed app it can neither fetch nor build: the app stays, and A takes apps again.
Refuse ==
    /\ phase \in HoldsRoom /\ OnlyHere /\ ~building
    /\ Routed \/ (Carried /\ Heeds # "not-only")
    /\ phase' = "cancelled" /\ drains' = FALSE
    /\ UNCHANGED place /\ Same

End ==
    /\ phase = "started"
    /\ phase' = "done"
    /\ UNCHANGED <<place, drains>> /\ Same

(* ---- the agents, of an app they see ---- *)

Stage ==
    /\ phase = "booked" /\ Routed /\ ~OnlyHere
    /\ phase' = "staged"
    /\ UNCHANGED <<place, drains>> /\ Same

Stopped ==
    /\ phase = "staged" /\ Routed
    /\ phase' = "switched" /\ place' = "B"
    /\ UNCHANGED drains /\ Same

Runs ==
    /\ phase = "switched" /\ Routed /\ starts
    /\ phase' = "started"
    /\ UNCHANGED <<place, drains>> /\ Same

\* The build under way ends, and works or not.
BuildEnds ==
    /\ building
    /\ building' = FALSE /\ built' \in {built, TRUE}
    /\ UNCHANGED <<phase, place, drains, down, folder, starts, flips>>

Acts == Book \/ Carry \/ Refuse \/ End \/ Stage \/ Stopped \/ Runs \/ BuildEnds

(* ---- time, and the operator ---- *)

Overdue ==
    /\ phase \in HoldsRoom /\ ~ENABLED Acts
    /\ phase' = "cancelled" /\ drains' = FALSE
    /\ UNCHANGED place /\ Same

StartOverdue ==
    /\ Started /\ phase = "switched" /\ ~ENABLED Acts
    /\ phase' = "started"
    /\ UNCHANGED <<place, drains>> /\ Same

Flip ==
    /\ flips < MaxFlips
    /\ down' = ~down /\ flips' = flips + 1
    /\ UNCHANGED <<phase, place, drains, building, built, folder, starts>>

Next == Acts \/ Overdue \/ StartOverdue \/ Flip

Spec == Init /\ [][Next]_vars /\ WF_vars(Acts) /\ WF_vars(Overdue) /\ WF_vars(StartOverdue)

TypeOK ==
    /\ phase \in InFlight \cup {"none", "done", "cancelled"}
    /\ place \in {"A", "B"} /\ drains \in BOOLEAN /\ flips \in 0..MaxFlips
    /\ {building, built, down, folder, starts} \subseteq BOOLEAN

\* An app whose only build is on A stays there.
KeepsItsOnlyBuild == OnlyHere => place = "A"

\* A move that is booked ends, so neither server waits on it for good.
MoveEnds == phase \in InFlight ~> phase \notin InFlight

\* A drain empties its server, unless what is left there can run nowhere else.
DrainEmpties == drains ~> (place = "B" \/ OnlyHere)
=============================================================================
