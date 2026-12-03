------------------------------- MODULE SignUp -------------------------------
(***************************************************************************)
(* Open sign-up (decision 0041; Accounts::team_of in                       *)
(* crates/application/src/accounts.rs).                                    *)
(*                                                                         *)
(* On a control plane open to sign-up, someone signed in with GitHub who is *)
(* on no team gets a team of their own. Their requests run at once (two    *)
(* tabs, the dashboard's reads, `weft login`): each reads which teams they *)
(* are on, and one that finds none adds them to a team. Meanwhile a member *)
(* of another team may add them, and remove them again. Reading and adding *)
(* are two calls to the store, so any interleaving can happen.             *)
(*                                                                         *)
(* Mode "derived": the team is named for the login, so every request adds  *)
(* them to the same one, and adding a member who is there changes nothing. *)
(* "fresh": each request makes a team with a new id. "atsignin": only the  *)
(* sign-in itself joins them up; later requests only read.                 *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Requests,   \* the person's requests, each running again and again
    Mode

Own == "own"            \* the team named for the login (mode "derived")
Other == "acme"         \* a team a member may add them to and remove them from

Teams == {Own, Other} \cup Requests

VARIABLES
    member,     \* the teams the person is a member of
    made,       \* the teams sign-up made
    pc,         \* each request: "idle", or "read" (it has read the store and not yet acted)
    saw,        \* each request: whether its read found them on a team
    first,      \* each request: still the sign-in, in mode "atsignin"
    added,      \* the member of the other team has added them (at most once)
    removed     \* ... and removed them (at most once)

vars == <<member, made, pc, saw, first, added, removed>>

TypeOK ==
    /\ member \subseteq Teams
    /\ made \subseteq Teams \ {Other}
    /\ pc \in [Requests -> {"idle", "read"}]
    /\ saw \in [Requests -> BOOLEAN]
    /\ first \in [Requests -> BOOLEAN]
    /\ added \in BOOLEAN
    /\ removed \in BOOLEAN

Init ==
    /\ member = {}
    /\ made = {}
    /\ pc = [r \in Requests |-> "idle"]
    /\ saw = [r \in Requests |-> FALSE]
    /\ first = [r \in Requests |-> TRUE]
    /\ added = FALSE
    /\ removed = FALSE

\* A request asks the store which teams the person is on.
Read(r) ==
    /\ pc[r] = "idle"
    /\ pc' = [pc EXCEPT ![r] = "read"]
    /\ saw' = [saw EXCEPT ![r] = member # {}]
    /\ UNCHANGED <<member, made, first, added, removed>>

\* The team a request adds them to.
TeamFor(r) == IF Mode = "fresh" THEN r ELSE Own

\* On no team when it read: add them to a team (unless only the sign-in may, and this is not it).
Join(r) ==
    /\ pc[r] = "read"
    /\ IF ~saw[r] /\ (Mode # "atsignin" \/ first[r])
          THEN /\ member' = member \cup {TeamFor(r)}
               /\ made' = made \cup {TeamFor(r)}
          ELSE UNCHANGED <<member, made>>
    /\ pc' = [pc EXCEPT ![r] = "idle"]
    /\ first' = [first EXCEPT ![r] = FALSE]
    /\ UNCHANGED <<saw, added, removed>>

AddedElsewhere ==
    /\ ~added
    /\ added' = TRUE
    /\ member' = member \cup {Other}
    /\ UNCHANGED <<made, pc, saw, first, removed>>

\* Removed from every team they are on, the one sign-up made included (a co-member may remove them).
RemovedFromAll ==
    /\ ~removed
    /\ member # {}
    /\ removed' = TRUE
    /\ member' = {}
    /\ UNCHANGED <<made, pc, saw, first, added>>

Next ==
    \/ \E r \in Requests : Read(r) \/ Join(r)
    \/ AddedElsewhere
    \/ RemovedFromAll

Spec == Init /\ [][Next]_vars /\ \A r \in Requests : WF_vars(Read(r)) /\ WF_vars(Join(r))

(* However the requests interleave, sign-up makes at most one team for a person. *)
OneTeamMade == Cardinality(made) <= 1

(* Sign-up only ever puts them on a team made for them, never on someone else's. *)
OnlyTheirOwn == made \subseteq Teams \ {Other}

(* Someone signed in who keeps using Weft ends up on a team, even after being removed from every one. *)
EndUpOnATeam == <>[](member # {})
=============================================================================
