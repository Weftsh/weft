------------------------------ MODULE DomainProof ------------------------------
(***************************************************************************)
(* A custom domain another team holds, moved to the team that proves it   *)
(* owns it (decision 0182; crates/application/src/domains.rs and the       *)
(* domain store's `move_to`).                                              *)
(*                                                                         *)
(* A domain belongs to one project. A team adding a domain another team's  *)
(* project holds reads the proof its DNS publishes for that team, a TXT    *)
(* record, and moves the domain from the project it read to its own, by a  *)
(* compare-and-set on that project: when the domain changed hands in       *)
(* between, it reads again. A remove takes a domain from the project that  *)
(* asks only.                                                              *)
(*                                                                         *)
(* The owner's DNS publishes its proof; the squatter's DNS holds none. The *)
(* squatter adds the domain when it is free and removes it, as often as    *)
(* `Changes` allows, and its remove requests may arrive late. The owner    *)
(* never removes it.                                                       *)
(*                                                                         *)
(* Mode "correct" is the design. "byname" removes a domain from whichever  *)
(* project holds it; "blind" moves it without comparing the project it     *)
(* read, and says it moved when there was nothing to move; "trusting"      *)
(* moves it for a team whose proof was never read.                         *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Changes,    \* how many times the squatter may add or remove the domain
    Mode

Owner == "owner"
Squatter == "squatter"
None == "none"
Holders == {Owner, Squatter, None}

VARIABLES
    holder,     \* whose project holds the domain
    pc,         \* the owner's add: "idle", "moving" (its proof read), "done" (answered: the domain is its)
    seen,       \* the holder the owner's add read before it moved the domain
    removing,   \* a remove of the squatter's on its way, asked while its project held the domain
    changes     \* the squatter's adds and removes so far

vars == <<holder, pc, seen, removing, changes>>

TypeOK ==
    /\ holder \in Holders
    /\ pc \in {"idle", "moving", "done"}
    /\ seen \in Holders
    /\ removing \in BOOLEAN
    /\ changes \in 0..Changes

Init ==
    /\ holder = Squatter
    /\ pc = "idle"
    /\ seen = None
    /\ removing = FALSE
    /\ changes = 0

\* The owner adds the domain: free, it is inserted; another team's, its proof is read, and the DNS holds it.
OwnerAdds ==
    /\ pc = "idle"
    /\ IF holder = None
       THEN /\ holder' = Owner
            /\ pc' = "done"
            /\ UNCHANGED seen
       ELSE /\ pc' = "moving"
            /\ seen' = holder
            /\ UNCHANGED holder
    /\ UNCHANGED <<removing, changes>>

\* The domain moved from the project read to the owner's, or the owner reads again.
OwnerMoves ==
    /\ pc = "moving"
    /\ IF Mode = "blind"
       THEN /\ holder' = IF holder = None THEN None ELSE Owner
            /\ pc' = "done"
       ELSE IF holder = seen
            THEN /\ holder' = Owner
                 /\ pc' = "done"
            ELSE /\ pc' = "idle"
                 /\ UNCHANGED holder
    /\ UNCHANGED <<seen, removing, changes>>

SquatterAdds ==
    /\ changes < Changes
    /\ holder = None
    /\ holder' = Squatter
    /\ changes' = changes + 1
    /\ UNCHANGED <<pc, seen, removing>>

\* Only in mode "trusting": the squatter's add moves the domain to its project with no proof read.
SquatterTakes ==
    /\ Mode = "trusting"
    /\ changes < Changes
    /\ holder = Owner
    /\ holder' = Squatter
    /\ changes' = changes + 1
    /\ UNCHANGED <<pc, seen, removing>>

SquatterAsksRemove ==
    /\ changes < Changes
    /\ holder = Squatter
    /\ ~removing
    /\ removing' = TRUE
    /\ changes' = changes + 1
    /\ UNCHANGED <<holder, pc, seen>>

\* The remove arrives, however late: it takes the domain from the squatter's project alone.
ServeRemove ==
    /\ removing
    /\ removing' = FALSE
    /\ holder' = IF Mode = "byname" \/ holder = Squatter THEN None ELSE holder
    /\ UNCHANGED <<pc, seen, changes>>

Next ==
    \/ OwnerAdds
    \/ OwnerMoves
    \/ SquatterAdds
    \/ SquatterTakes
    \/ SquatterAsksRemove
    \/ ServeRemove

Spec == Init /\ [][Next]_vars /\ WF_vars(OwnerAdds \/ OwnerMoves) /\ WF_vars(ServeRemove)

\* Once the owner is told the domain is its, it is, from then on: no late remove and no other team takes it away.
Kept == pc = "done" => holder = Owner

\* However the squatter adds and removes it, the owner's add ends with the domain its own.
OwnerGetsIt == <>(pc = "done")
=============================================================================
