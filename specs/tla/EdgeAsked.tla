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
(* edge holds. So does connecting another account in this one's place,     *)
(* which leaves what stands here: the last look with its token, whoever    *)
(* asked being told of an address that may still be made or is not taken   *)
(* back.                                                                   *)
(*                                                                         *)
(* Mode "correct": what is asked for is kept before the provider is asked, *)
(* and forgotten only once an edge holds the address or the provider no    *)
(* longer has it; the pass looks under the edge lock, and takes a lost     *)
(* answer for an address never made only once the call can act no more.    *)
(* "unrecorded": nothing is kept, and a refusal after the address was made *)
(* gives it back once. "hasty": a lost answer is taken for an address      *)
(* never made at once. "unlocked": the pass looks while edge mode is being *)
(* turned on. "blind": it gives back what was asked for without reading    *)
(* the edge. "leaving": connecting another account does.                   *)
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
    told,       \* the team was told of an address Weft can look for no more
    faults

vars == <<pc, kept, known, address, edge, told, faults>>

Init ==
    /\ pc = "idle" /\ kept = FALSE /\ known = FALSE
    /\ address = "none" /\ edge = FALSE /\ told = FALSE /\ faults = Faults

Keeps == Mode # "unrecorded"

Goes == UNCHANGED faults
Wrong == faults > 0 /\ faults' = faults - 1

-----------------------------------------------------------------------------
(* Turning edge mode on, under the team's edge lock *)

Begin ==
    /\ pc = "idle" /\ pc' = "ask"
    /\ kept' = Keeps
    /\ UNCHANGED <<known, address, edge, told, faults>>

Made ==
    /\ pc = "ask" /\ Goes
    /\ address' = "made" /\ pc' = "start" /\ known' = Keeps
    /\ UNCHANGED <<kept, edge, told>>

\* The provider would not make one.
Refused ==
    /\ pc = "ask" /\ Wrong
    /\ pc' = "done" /\ kept' = FALSE
    /\ UNCHANGED <<known, address, edge, told>>

AnswerLost ==
    /\ pc = "ask" /\ Wrong
    /\ address' \in {"none", "coming", "made"}
    /\ pc' = "done"
    /\ UNCHANGED <<kept, known, edge, told>>

Started ==
    /\ pc = "start" /\ Goes
    /\ edge' = TRUE /\ pc' = "done" /\ kept' = FALSE
    /\ UNCHANGED <<known, address, told>>

\* The provider would not route it, or a server it would name left: the address is to be given back.
NotStarted ==
    /\ pc = "start" /\ Wrong
    /\ pc' = "clean"
    /\ UNCHANGED <<kept, known, address, edge, told>>

\* The store recorded the edge, or did not, and its answer was lost.
StoreLost ==
    /\ pc = "start" /\ Wrong
    /\ edge' \in BOOLEAN
    /\ pc' = IF Keeps THEN "done" ELSE "clean"
    /\ UNCHANGED <<kept, known, address, told>>

Clean ==
    /\ pc = "clean" /\ Goes
    /\ address' = "gone" /\ kept' = FALSE /\ pc' = "done"
    /\ UNCHANGED <<known, edge, told>>

NotCleaned ==
    /\ pc = "clean" /\ Wrong
    /\ pc' = "done"
    /\ UNCHANGED <<kept, known, address, edge, told>>

Stops ==
    /\ pc \in {"ask", "start", "clean"} /\ Wrong
    /\ pc' = "done"
    /\ UNCHANGED <<kept, known, address, edge, told>>

-----------------------------------------------------------------------------
\* The call that was given up acts after all, or does not.
Lands ==
    /\ address = "coming"
    /\ address' \in {"none", "made"}
    /\ UNCHANGED <<pc, kept, known, edge, told, faults>>

\* The edge's pass, under the team's edge lock, which turning edge mode on holds until it is done.
Pass ==
    /\ kept
    /\ pc = "done" \/ Mode = "unlocked"
    /\ address # "coming" \/ Mode = "hasty"
    /\ kept' = FALSE
    /\ address' = IF address = "made" /\ (~edge \/ Mode = "blind") THEN "gone" ELSE address
    /\ UNCHANGED <<pc, known, edge, told, faults>>

\* Another account connected in this one's place, under the same lock. What an edge holds is its own to give back.
Leave ==
    /\ kept /\ pc = "done"
    /\ kept' = FALSE
    /\ \/ /\ Goes
          /\ address' = IF address = "made" /\ (~edge \/ Mode = "leaving") THEN "gone" ELSE address
          /\ told' = (told \/ address = "coming")
       \/ \* The provider does not take it back.
          /\ ~edge /\ Wrong
          /\ told' = TRUE /\ UNCHANGED address
    /\ UNCHANGED <<pc, known, edge>>

Next ==
    \/ Begin \/ Made \/ Refused \/ AnswerLost \/ Started \/ NotStarted \/ StoreLost \/ Clean \/ NotCleaned
    \/ Stops \/ Lands \/ Pass \/ Leave

Spec == Init /\ [][Next]_vars /\ WF_vars(Lands) /\ WF_vars(Pass) /\ WF_vars(Made \/ Started \/ Clean)

-----------------------------------------------------------------------------
TypeOK ==
    /\ pc \in {"idle", "ask", "start", "clean", "done"}
    /\ address \in {"none", "coming", "made", "gone"}
    /\ {kept, known, edge, told} \subseteq BOOLEAN
    /\ faults \in 0..Faults

\* The address of an edge that is on is never given back.
HeldByItsEdge == edge => address = "made"

\* In the end every address the provider made is an edge's, was given back, or is one the team was told of: nobody pays
\* for one Weft forgot.
NoneLeftBilled == [](address = "made" => <>(edge \/ address = "gone" \/ told))
=============================================================================
