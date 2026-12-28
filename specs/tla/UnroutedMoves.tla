--------------------------- MODULE UnroutedMoves ---------------------------
(***************************************************************************)
(* Every move ends, whatever the agents never say (decision 0071;          *)
(* crates/application/src/unrouted_moves.rs, moving.rs). Moves.tla has the *)
(* steps of a move whose app both agents see, and takes for granted that   *)
(* each is reported. Here nothing is: an app is known to an agent only     *)
(* while a routing table names it, and an app with no build that worked,   *)
(* one the operator took down, or one its team stopped, is in none; and an *)
(* app that never starts on the target is never reported running.          *)
(*                                                                         *)
(* One app placed on A, which a person drains until it is empty. It may be *)
(* building its first build on A, be taken down and put back, be stopped   *)
(* and started, and come from a folder whose only build is where it was    *)
(* made: the team has no bucket, or one that does not hold the build. A person may connect a bucket at   *)
(* any time, and A sends it the builds made before that on its own, later  *)
(* or never (too large, or its app wrote into it): nothing here counts on  *)
(* Sent.                                                                   *)
(* It may also be deployed again, from a commit or a folder, while nothing *)
(* moves it, as when another app of the drain is on its way. A deploy may  *)
(* start a stopped app as it goes live, or leave it stopped. A deploy that *)
(* ends between the question a booking asks and the booking is one that    *)
(* ends just after it: nobody looks at the booking in between.             *)
(* The moves loop runs much more often than a deadline passes, and agents  *)
(* call in much more often too: a deadline is taken only when nobody has   *)
(* another step to take.                                                   *)
(*                                                                         *)
(* The loop looks at all of a team's moves at once and then takes a turn   *)
(* for each that nothing routes, so an app may be put back or started in   *)
(* between. Its turn asks again of that app alone. What happens between that second     *)
(* question and the step it leads to is one that happens just after it.    *)
(* One look may be for every team (moves_due.rs): a pass looks once and    *)
(* then takes each team's turn, one after another, so by the last of them  *)
(* the look is as old as the pass is long. Nothing here says how old one   *)
(* is: anything may happen between Look and the turn. An app that nothing  *)
(* routes only after the look is found by the next pass's.                 *)
(*                                                                         *)
(*   Carried   the loop takes a move no agent sees through its steps       *)
(*   Started   a move whose app is never reported running starts all the   *)
(*             same once it has waited its time                            *)
(*   Heeds     what the loop waits for or refuses first: "all", or nothing *)
(*             of a build under way ("not-builds"), or of an app's only    *)
(*             build ("not-only"); or a move is booked without asking      *)
(*             whether the app has its only build here ("not-asked"), or   *)
(*             as soon as there is a bucket ("not-the-bucket"); or         *)
(*             its turn acts on what the look remembered ("not-again"); or *)
(*             the move of an app its team stopped is left to the agents   *)
(*             ("not-stopped")                                             *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS MaxFlips, Carried, Started, Heeds

ASSUME Heeds \in {"all", "not-builds", "not-only", "not-asked", "not-the-bucket", "not-again", "not-stopped"}

VARIABLES
    phase,      \* the newest move's phase, as in Moves.tla
    place,      \* the server the app is placed on
    drains,     \* A is draining
    building,   \* a build of it is under way on A
    built,      \* a build of it worked, and is on A
    down,       \* the operator took it down
    stopped,    \* its team stopped it
    folder,     \* it came from a folder: no other server can build it
    bucket,     \* the team has a bucket
    held,       \* the bucket holds its build
    starts,     \* its process starts on B
    looked,     \* the loop's last look found its move to be one no agent sees, with no build under way
    flips       \* how often it was taken down, put back, stopped, started or deployed again

vars == <<phase, place, drains, building, built, down, stopped, folder, bucket, held, starts, looked, flips>>

InFlight == {"booked", "staged", "switched", "started"}
HoldsRoom == {"booked", "staged"}

\* Whether a routing table names it, so that the agents see its move.
Routed == built /\ ~down /\ ~stopped
\* Its build cannot be had anywhere else.
OnlyHere == built /\ folder /\ ~held

Init ==
    /\ phase = "none" /\ place = "A" /\ drains = TRUE /\ flips = 0
    /\ building \in BOOLEAN /\ built \in BOOLEAN /\ down \in BOOLEAN /\ stopped \in BOOLEAN
    /\ folder \in BOOLEAN /\ starts \in BOOLEAN /\ looked = FALSE
    /\ bucket \in BOOLEAN /\ held \in {FALSE, built /\ bucket}

SameApp == UNCHANGED <<building, built, down, stopped, folder, bucket, held, starts, flips>>
Same == SameApp /\ UNCHANGED looked

(* ---- the moves loop ---- *)

Book ==
    /\ drains /\ place = "A" /\ phase \notin InFlight
    /\ Heeds = "not-asked" \/ (Heeds = "not-the-bucket" /\ bucket) \/ ~OnlyHere
    /\ phase' = "booked"
    /\ UNCHANGED <<place, drains>> /\ Same

\* No other server can ever get its build: the drain is refused, or stops where it is, and A takes apps again. With a
\* bucket that does not hold the build yet, neither this nor Book is taken: the drain waits, and asks again.
Keep ==
    /\ drains /\ place = "A" /\ phase \notin InFlight
    /\ Heeds # "not-asked" /\ OnlyHere /\ ~bucket
    /\ drains' = FALSE
    /\ UNCHANGED <<phase, place>> /\ Same

\* Whether its move is the loop's to take on: nothing routes it, and no build of it is waited for.
Unseen ==
    /\ IF Heeds = "not-stopped" THEN ~built \/ down ELSE ~Routed
    /\ Heeds = "not-builds" \/ ~building

\* The look at every move of the team at once.
Look ==
    /\ Carried /\ ~looked /\ phase \in InFlight /\ Unseen
    /\ looked' = TRUE
    /\ UNCHANGED <<phase, place, drains>> /\ SameApp

\* The turn of a move the look found, which asks again whether it still is one.
Turn == looked /\ phase \in InFlight /\ (Heeds = "not-again" \/ Unseen)

\* Nothing of it runs anywhere, so there is nothing to stage, stop or start.
Carry ==
    /\ Turn
    /\ phase \in HoldsRoom => (Heeds = "not-only" \/ ~OnlyHere)
    /\ phase' = "done" /\ place' = "B" /\ looked' = FALSE
    /\ UNCHANGED drains /\ SameApp

\* Its turn finds it put back or started, or its move over: it is left to the agents.
Leave ==
    /\ looked /\ ~Turn
    /\ looked' = FALSE
    /\ UNCHANGED <<phase, place, drains>> /\ SameApp

\* As the target's agent does with a routed app it can neither fetch nor build: the app stays, and A takes apps again.
Refuse ==
    /\ phase \in HoldsRoom /\ OnlyHere /\ ~building
    /\ Routed \/ (Turn /\ Heeds # "not-only")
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

\* The build under way ends, and works or not. One that works may be the deploy that starts a stopped app.
BuildEnds ==
    /\ building
    /\ building' = FALSE /\ built' \in {built, TRUE}
    /\ stopped' \in IF built' THEN {stopped, FALSE} ELSE {stopped}
    /\ UNCHANGED <<phase, place, drains, down, folder, bucket, held, starts, looked, flips>>

Acts == Book \/ Keep \/ Look \/ Carry \/ Leave \/ Refuse \/ End \/ Stage \/ Stopped \/ Runs \/ BuildEnds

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
    /\ UNCHANGED <<phase, place, drains, building, built, stopped, folder, bucket, held, starts, looked>>

\* Its team stops it, or starts it again.
StopOrStart ==
    /\ flips < MaxFlips
    /\ stopped' = ~stopped /\ flips' = flips + 1
    /\ UNCHANGED <<phase, place, drains, building, built, down, folder, bucket, held, starts, looked>>

\* A newer build of it is ready on A, and is the one routed from now on.
Deployed ==
    /\ flips < MaxFlips /\ place = "A" /\ phase \notin InFlight /\ ~building
    /\ built' = TRUE /\ folder' \in BOOLEAN /\ held' = FALSE /\ flips' = flips + 1
    /\ stopped' \in {stopped, FALSE}
    /\ UNCHANGED <<phase, place, drains, building, down, bucket, starts, looked>>

\* A person connects the team's bucket, which holds nothing yet.
Connect ==
    /\ ~bucket
    /\ bucket' = TRUE
    /\ UNCHANGED <<phase, place, drains, building, built, down, stopped, folder, held, starts, looked, flips>>

\* A's agent has sent the bucket its build.
Sent ==
    /\ bucket /\ built /\ ~held /\ place = "A"
    /\ held' = TRUE
    /\ UNCHANGED <<phase, place, drains, building, built, down, stopped, folder, bucket, starts, looked, flips>>

Next == Acts \/ Overdue \/ StartOverdue \/ Flip \/ StopOrStart \/ Deployed \/ Connect \/ Sent

Spec == Init /\ [][Next]_vars /\ WF_vars(Acts) /\ WF_vars(Overdue) /\ WF_vars(StartOverdue)

TypeOK ==
    /\ phase \in InFlight \cup {"none", "done", "cancelled"}
    /\ place \in {"A", "B"} /\ drains \in BOOLEAN /\ flips \in 0..MaxFlips
    /\ {building, built, down, stopped, folder, bucket, held, starts, looked} \subseteq BOOLEAN
    /\ held => built /\ bucket

\* An app whose only build is on A stays there.
KeepsItsOnlyBuild == OnlyHere => place = "A"

\* No move is booked for an app whose only build is on A.
BooksWhatCanGo == [][phase' = "booked" /\ phase # "booked" => ~OnlyHere]_vars

\* The loop takes no move to its end while a table names its app: the agents would be in the middle of it. One that has
\* started has only its end left, which is the loop's to take whoever sees the app.
CarriesOnlyTheUnrouted ==
    [][phase' = "done" /\ phase \in InFlight \ {"started"} => ~Routed]_vars

\* A move that is booked ends, so neither server waits on it for good.
MoveEnds == phase \in InFlight ~> phase \notin InFlight

\* A drain empties its server, unless what is left there can run nowhere else.
DrainEmpties == drains ~> (place = "B" \/ OnlyHere)

\* And when it cannot, the server takes apps again, or the drain waits for the bucket to hold what is left there.
DrainEnds == drains ~> (place = "B" \/ ~drains \/ (bucket /\ OnlyHere))
=============================================================================
