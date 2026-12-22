------------------------------ MODULE EdgeAsked ------------------------------
(***************************************************************************)
(* The address a provider makes for a team's edge (decision 0086), from    *)
(* the moment it is asked for: the provider bills it until an edge holds   *)
(* it or it is given back, whatever happens in between.                    *)
(*                                                                         *)
(* Turning edge mode on asks the provider for an address, routes it and    *)
(* records the edge. The provider may make the address and its answer be   *)
(* lost, or make it a while after the call was given up; it may refuse to  *)
(* route it, or to take it back; the store may record the edge and its     *)
(* answer be lost; and the control plane may stop, or its caller hang up,  *)
(* at any moment. The edge's own pass looks at what was asked for and no   *)
(* edge holds.                                                             *)
(*                                                                         *)
(* Mode "correct": what is asked for is kept before the provider is asked, *)
(* and forgotten only once an edge holds the address or the provider no    *)
(* longer has it; the pass looks under the edge lock, and takes a lost     *)
(* answer for an address never made only once the call can act no more.    *)
(* "unrecorded": nothing is kept, and a refusal after the address was made *)
(* gives it back once. "hasty": a lost answer is taken for an address      *)
(* never made at once. "unlocked": the pass looks while edge mode is being *)
(* turned on. "blind": it gives back what was asked for without reading    *)
(* the edge.                                                               *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Mode,
    Faults      \* how many calls may go wrong, and how often the control plane may stop

VARIABLES
    pc,         \* turning edge mode on: "idle", "ask", "start", "clean", "done"
    kept,       \* what was asked for is kept
    known,      \* with the provider's id for the address
    address,    \* at the provider: "none", "coming" (a call given up may still make it), "made" or "gone"
    edge,       \* an edge is recorded with the address
    faults

vars == <<pc, kept, known, address, edge, faults>>

Init ==
    /\ pc = "idle" /\ kept = FALSE /\ known = FALSE
    /\ address = "none" /\ edge = FALSE /\ faults = Faults

Keeps == Mode # "unrecorded"

Goes == UNCHANGED faults
Wrong == faults > 0 /\ faults' = faults - 1

-----------------------------------------------------------------------------
(* Turning edge mode on, under the team's edge lock *)

Begin ==
    /\ pc = "idle" /\ pc' = "ask"
    /\ kept' = Keeps
    /\ UNCHANGED <<known, address, edge, faults>>

Made ==
    /\ pc = "ask" /\ Goes
    /\ address' = "made" /\ pc' = "start" /\ known' = Keeps
    /\ UNCHANGED <<kept, edge>>

\* The provider would not make one.
Refused ==
    /\ pc = "ask" /\ Wrong
    /\ pc' = "done" /\ kept' = FALSE
    /\ UNCHANGED <<known, address, edge>>

AnswerLost ==
    /\ pc = "ask" /\ Wrong
    /\ address' \in {"none", "coming", "made"}
    /\ pc' = "done"
    /\ UNCHANGED <<kept, known, edge>>

Started ==
    /\ pc = "start" /\ Goes
    /\ edge' = TRUE /\ pc' = "done" /\ kept' = FALSE
    /\ UNCHANGED <<known, address>>

\* The provider would not route it, or a server it would name left: the address is to be given back.
NotStarted ==
    /\ pc = "start" /\ Wrong
    /\ pc' = "clean"
    /\ UNCHANGED <<kept, known, address, edge>>

\* The store recorded the edge, or did not, and its answer was lost.
StoreLost ==
    /\ pc = "start" /\ Wrong
    /\ edge' \in BOOLEAN
    /\ pc' = IF Keeps THEN "done" ELSE "clean"
    /\ UNCHANGED <<kept, known, address>>

Clean ==
    /\ pc = "clean" /\ Goes
    /\ address' = "gone" /\ kept' = FALSE /\ pc' = "done"
    /\ UNCHANGED <<known, edge>>

NotCleaned ==
    /\ pc = "clean" /\ Wrong
    /\ pc' = "done"
    /\ UNCHANGED <<kept, known, address, edge>>

Stops ==
    /\ pc \in {"ask", "start", "clean"} /\ Wrong
    /\ pc' = "done"
    /\ UNCHANGED <<kept, known, address, edge>>

-----------------------------------------------------------------------------
\* The call that was given up acts after all, or does not.
Lands ==
    /\ address = "coming"
    /\ address' \in {"none", "made"}
    /\ UNCHANGED <<pc, kept, known, edge, faults>>

\* The edge's pass, under the team's edge lock, which turning edge mode on holds until it is done.
Pass ==
    /\ kept
    /\ pc = "done" \/ Mode = "unlocked"
    /\ address # "coming" \/ Mode = "hasty"
    /\ kept' = FALSE
    /\ address' = IF address = "made" /\ (~edge \/ Mode = "blind") THEN "gone" ELSE address
    /\ UNCHANGED <<pc, known, edge, faults>>

Next ==
    \/ Begin \/ Made \/ Refused \/ AnswerLost \/ Started \/ NotStarted \/ StoreLost \/ Clean \/ NotCleaned
    \/ Stops \/ Lands \/ Pass

Spec == Init /\ [][Next]_vars /\ WF_vars(Lands) /\ WF_vars(Pass) /\ WF_vars(Made \/ Started \/ Clean)

-----------------------------------------------------------------------------
TypeOK ==
    /\ pc \in {"idle", "ask", "start", "clean", "done"}
    /\ address \in {"none", "coming", "made", "gone"}
    /\ {kept, known, edge} \subseteq BOOLEAN
    /\ faults \in 0..Faults

\* The address of an edge that is on is never given back.
HeldByItsEdge == edge => address = "made"

\* In the end every address the provider made is an edge's or was given back: nobody pays for one Weft forgot.
NoneLeftBilled == [](address = "made" => <>(edge \/ address = "gone"))
=============================================================================
