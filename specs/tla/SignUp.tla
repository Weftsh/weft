------------------------------- MODULE SignUp -------------------------------
(***************************************************************************)
(* Open sign-up (decisions 0041 and 0219;       *)
(* Accounts::team_of in crates/application/src/accounts.rs and            *)
(* AccountStore::found_team).                                              *)
(*                                                                         *)
(* On a control plane open to sign-up, someone signed in with GitHub who is *)
(* on no team gets a team of their own. Their requests run at once (two    *)
(* tabs, the dashboard's reads, `weft login`): each reads which teams they *)
(* are on, and one that finds none founds a team, a second call to the     *)
(* store, so any interleaving can happen. Meanwhile a member of another    *)
(* team may add them, which only asks them: they say yes, or start a team  *)
(* of their own instead, or the member takes it back; and whoever is on a  *)
(* team with them may remove them.                                         *)
(* The team named for their login may be somebody else's already: GitHub  *)
(* gives a login that was given up to whoever asks for it next.            *)
(*                                                                         *)
(* Mode "founded": founding is one step of the store's. It finds them on a *)
(* team, or makes them the first member of the team named for their login *)
(* if that one was never founded, or else of a team with a new id. A       *)
(* request that finds them asked and on no team founds none. "added", as   *)
(* it was: the same, but whoever a member adds is on the team at once.     *)
(* "derived", as it was: every request adds them to the team named for the *)
(* login, whoever is on it. "fresh": each request makes a team with a new  *)
(* id. "atsignin": only the sign-in itself founds; later requests only     *)
(* read.                                                                   *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Requests,   \* the person's requests, each running again and again
    Mode

Own == "own"            \* the team named for the login
Other == "acme"         \* a team a member may add them to and remove them from

Teams == {Own, Other} \cup Requests    \* the requests' names stand for the new ids they bring

VARIABLES
    member,     \* the teams the person is a member of
    made,       \* the teams sign-up made for them
    taken,      \* the team named for the login was founded by an account that had the login before them
    pc,         \* each request: "idle", or "read" (it has read the store and not yet acted)
    saw,        \* each request: whether its read found them on a team
    first,      \* each request: still the sign-in, in mode "atsignin"
    added,      \* the member of the other team has added them (at most once)
    asked,      \* and they have not answered yet
    said,       \* they said yes to it
    out         \* the teams somebody removed them from (at most once)

vars == <<member, made, taken, pc, saw, first, added, asked, said, out>>

TypeOK ==
    /\ member \subseteq Teams
    /\ made \subseteq Teams \ {Other}
    /\ taken \in BOOLEAN
    /\ pc \in [Requests -> {"idle", "read"}]
    /\ saw \in [Requests -> BOOLEAN]
    /\ first \in [Requests -> BOOLEAN]
    /\ added \in BOOLEAN
    /\ asked \in BOOLEAN
    /\ said \in BOOLEAN
    /\ out \subseteq Teams

Init ==
    /\ member = {}
    /\ made = {}
    /\ taken \in BOOLEAN
    /\ pc = [r \in Requests |-> "idle"]
    /\ saw = [r \in Requests |-> FALSE]
    /\ first = [r \in Requests |-> TRUE]
    /\ added = FALSE
    /\ asked = FALSE
    /\ said = FALSE
    /\ out = {}

\* A request asks the store which teams the person is on, and whether one has asked them.
Read(r) ==
    /\ pc[r] = "idle"
    /\ pc' = [pc EXCEPT ![r] = "read"]
    /\ saw' = [saw EXCEPT ![r] = member # {} \/ asked]
    /\ UNCHANGED <<member, made, taken, first, added, asked, said, out>>

\* The team the store founds for them: none where it finds them on one as it does.
FoundsOne ==
    IF member # {} THEN {}
    ELSE IF ~taken /\ Own \notin made THEN {Own}
    ELSE {CHOOSE id \in Requests \ made : TRUE}   \* an id nobody has had

\* The teams a request puts them on.
Founds(r) ==
    CASE Mode = "derived" -> {Own}
      [] Mode = "fresh" -> {r}
      [] OTHER -> FoundsOne

\* On no team when it read: found one (unless only the sign-in may, and this is not it).
Join(r) ==
    /\ pc[r] = "read"
    /\ LET teams == IF ~saw[r] /\ (Mode # "atsignin" \/ first[r]) THEN Founds(r) ELSE {}
       IN  /\ member' = member \cup teams
           /\ made' = made \cup teams
    /\ pc' = [pc EXCEPT ![r] = "idle"]
    /\ first' = [first EXCEPT ![r] = FALSE]
    /\ UNCHANGED <<taken, saw, added, asked, said, out>>

AddedElsewhere ==
    /\ ~added
    /\ added' = TRUE
    /\ IF Mode = "founded" THEN asked' = TRUE /\ UNCHANGED member
                           ELSE member' = member \cup {Other} /\ UNCHANGED asked
    /\ UNCHANGED <<made, taken, pc, saw, first, said, out>>

\* They press the button of the team that asked them: on it, and asked no more, in one step.
SaysYes ==
    /\ asked
    /\ asked' = FALSE
    /\ said' = TRUE
    /\ member' = member \cup {Other}
    /\ UNCHANGED <<made, taken, pc, saw, first, added, out>>

\* Or start a team of their own instead, and may still say yes later.
OwnInstead ==
    /\ asked
    /\ member = {}
    /\ member' = FoundsOne
    /\ made' = made \cup FoundsOne
    /\ UNCHANGED <<taken, pc, saw, first, added, asked, said, out>>

TakenBack ==
    /\ asked
    /\ asked' = FALSE
    /\ UNCHANGED <<member, made, taken, pc, saw, first, added, said, out>>

\* Removed from every team they are on, the one they founded included: a co-member may.
RemovedFromAll ==
    /\ out = {}
    /\ member # {}
    /\ out' = member
    /\ member' = {}
    /\ UNCHANGED <<made, taken, pc, saw, first, added, asked, said>>

Next ==
    \/ \E r \in Requests : Read(r) \/ Join(r)
    \/ AddedElsewhere
    \/ SaysYes
    \/ OwnInstead
    \/ TakenBack
    \/ RemovedFromAll

\* Someone asked while they are on no team answers in the end; on one, they never have to.
Answers == member = {} /\ (SaysYes \/ OwnInstead)

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A r \in Requests : WF_vars(Read(r)) /\ WF_vars(Join(r))
    /\ WF_vars(Answers)

(* However the requests interleave, sign-up makes one team for a person, and one more once they are removed. *)
OneTeamMade == Cardinality(made) <= (IF out = {} THEN 1 ELSE 2) /\ Cardinality(member \cap made) <= 1

(* Sign-up only ever puts them on a team made for them, never on someone else's. *)
OnlyTheirOwn == made \subseteq Teams \ {Other}

(* The team an account founded under the login before them is never theirs, whatever its name. *)
NeverTheLoginsLastOwners == taken => Own \notin member

(* Nobody is on a team they were removed from, however often they ask, unless a member adds them again. *)
RemovedStaysOut == member \cap out \subseteq (IF added THEN {Other} ELSE {})

(* They act for no team but one sign-up made for them and one they said yes to: being added is not enough. *)
OnlyWhereTheySaidYes == member \subseteq made \cup (IF said THEN {Other} ELSE {})

(* Someone signed in who keeps using Weft ends up on a team, even after being removed from every one. *)
EndUpOnATeam == <>[](member # {})
=============================================================================
