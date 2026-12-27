----------------------------- MODULE SpreadEnded -----------------------------
(***************************************************************************)
(* A team reads in its activity log that a deploy's memory ended a spread  *)
(* of its production (decisions 1028 and 0029; `hand_memory` in            *)
(* crates/ports/src/figures.rs, both stores, and `claim_for` in            *)
(* crates/application/src/builds.rs).                                      *)
(*                                                                         *)
(* A server asks for work, of whichever control plane it reaches. That one *)
(* hands out the memory of the deploy that waits (Hand): where a spread    *)
(* has no room for it, the spread ends in that step. Then the claim goes   *)
(* on: it takes the job, or something of it fails, or the control plane    *)
(* stops, and the deploy waits for the next ask. The next hand-out finds   *)
(* no spread to end, so nothing but the log says that one did.             *)
(*                                                                         *)
(* When a spread has no room, and what it has, is SpreadMemory's.          *)
(*                                                                         *)
(* Mode "correct": the entry is written in the step that ends the spread.  *)
(* "claimed": once the claim is done. "returned": once the claim is done   *)
(* or has failed, by a control plane that did not stop. "asked": at every  *)
(* hand-out of a deploy that ended a spread, by what that deploy needs.    *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Planes,
    Deploys,    \* how many deploys there are, one after another, each with more memory than the one before
    Faults,     \* how many claims fail, or control planes stop: keeps the model finite
    Mode

VARIABLES
    deploy,     \* the newest deploy
    waits,      \* its job waits
    home,       \* the figure the app has at home, by the deploy it is of
    spread,     \* the figure the spread has, by the deploy it is of, or 0 while there is none
    ended,      \* ended[d]: how many spreads deploy d ended
    log,        \* log[d]: how many entries say so
    pc,         \* pc[p]: "idle", or "handed" once it handed out the memory and goes on with the claim
    owed,       \* owed[p]: the deploy whose entry plane p has yet to write, or 0
    faults

vars == <<deploy, waits, home, spread, ended, log, pc, owed, faults>>

Init ==
    /\ deploy = 1 /\ waits = FALSE /\ home = 1 /\ spread = 1
    /\ ended = [d \in 1..Deploys |-> 0] /\ log = [d \in 1..Deploys |-> 0]
    /\ pc = [p \in Planes |-> "idle"] /\ owed = [p \in Planes |-> 0]
    /\ faults = 0

Deployed ==
    /\ deploy < Deploys /\ ~waits
    /\ deploy' = deploy + 1 /\ waits' = TRUE
    /\ UNCHANGED <<home, spread, ended, log, pc, owed, faults>>

\* The autoscaler spreads the production again, with what its home has then.
Spread ==
    /\ spread = 0 /\ spread' = home
    /\ UNCHANGED <<deploy, waits, home, ended, log, pc, owed, faults>>

\* Plane p hands out the memory of the deploy that waits, under the pool's lock: a spread with less gets it, or ends.
Hand(p) ==
    /\ pc[p] = "idle" /\ waits
    /\ pc' = [pc EXCEPT ![p] = "handed"] /\ home' = deploy
    /\ \E room \in BOOLEAN :
        LET ends == spread \notin {0, deploy} /\ ~room
            says == IF Mode = "asked" THEN ends \/ ended[deploy] > 0 ELSE ends /\ Mode = "correct"
        IN
        /\ spread' = IF ends THEN 0 ELSE IF spread = 0 THEN 0 ELSE deploy
        /\ ended' = IF ends THEN [ended EXCEPT ![deploy] = @ + 1] ELSE ended
        /\ log' = IF says THEN [log EXCEPT ![deploy] = @ + 1] ELSE log
        /\ owed' = IF ends /\ ~says THEN [owed EXCEPT ![p] = deploy] ELSE owed
    /\ UNCHANGED <<deploy, waits, faults>>

\* The log once plane p has written what it owes, if it does.
Written(p) == IF owed[p] = 0 THEN log ELSE [log EXCEPT ![owed[p]] = @ + 1]

Done(p) == pc' = [pc EXCEPT ![p] = "idle"] /\ owed' = [owed EXCEPT ![p] = 0]

\* The claim takes the job, or finds that another took it.
Claims(p) ==
    /\ pc[p] = "handed" /\ Done(p)
    /\ waits' = FALSE /\ log' = Written(p)
    /\ UNCHANGED <<deploy, home, spread, ended, faults>>

\* Something fails after the hand-out, and the server is told so.
Fails(p) ==
    /\ pc[p] = "handed" /\ Done(p) /\ faults < Faults
    /\ faults' = faults + 1
    /\ log' = IF Mode = "returned" THEN Written(p) ELSE log
    /\ UNCHANGED <<deploy, waits, home, spread, ended>>

\* The control plane stops, and nothing remembers what it owed.
Stops(p) ==
    /\ pc[p] = "handed" /\ Done(p) /\ faults < Faults
    /\ faults' = faults + 1
    /\ UNCHANGED <<deploy, waits, home, spread, ended, log>>

Rests == deploy = Deploys /\ ~waits /\ spread # 0 /\ (\A p \in Planes : pc[p] = "idle") /\ UNCHANGED vars

Next == Deployed \/ Spread \/ Rests \/ \E p \in Planes : Hand(p) \/ Claims(p) \/ Fails(p) \/ Stops(p)

\* The server keeps asking, and a control plane goes on with what it began.
Spec == Init /\ [][Next]_vars /\ \A p \in Planes : WF_vars(Hand(p)) /\ WF_vars(Claims(p))

-----------------------------------------------------------------------------
TypeOK ==
    /\ deploy \in 1..Deploys /\ waits \in BOOLEAN /\ home \in 1..Deploys /\ spread \in 0..Deploys
    /\ ended \in [1..Deploys -> Nat] /\ log \in [1..Deploys -> Nat]
    /\ pc \in [Planes -> {"idle", "handed"}] /\ owed \in [Planes -> 0..Deploys]
    /\ faults \in 0..Faults

\* No entry tells of a spread that did not end, or tells of one twice.
NeverMore == \A d \in 1..Deploys : log[d] <= ended[d]

\* Every spread that ended is told of, in the end.
EndedIsTold == \A d \in 1..Deploys : ended[d] > 0 ~> log[d] = ended[d]
=============================================================================
