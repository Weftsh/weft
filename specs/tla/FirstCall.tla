----------------------------- MODULE FirstCall ------------------------------
(***************************************************************************)
(* A server's first call, which is the funnel's `server_connected`         *)
(* (decision 0028; ServerStore::called and `heartbeat` in                  *)
(* bins/control-plane/src/http/agent.rs).                                  *)
(*                                                                         *)
(* Calls name one server, of its team or of another, and any of them may   *)
(* be under way at once, at one control plane or at several. A call writes *)
(* the server's record, or is turned away where the record is another      *)
(* team's, and sends the event if its write was the first. Its control     *)
(* plane may stop between the two, and a send may fail: neither is tried   *)
(* again. A team may also bury the server before it ever called, which     *)
(* leaves a record that no call made. No record is ever deleted.           *)
(*                                                                         *)
(* Variant "twosteps" looks whether there is a record, then writes: the    *)
(* heartbeat until #1062, and also one statement that asks its own         *)
(* snapshot, which is as old as the statement's start.                     *)
(* Variant "unasked" sends before it knows whose the server is.            *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Calls,      \* the calls made, each once
    TeamOf,     \* TeamOf[c]: the team whose key call c carries
    Variant     \* "safe", "twosteps" or "unasked"

VARIABLES
    owner,      \* the team of the server's record, or "none" without one
    buried,     \* whether the record was made by burying the server
    phase,      \* phase[c]: where call c is
    found,      \* found[c]: whether c's look found its team's record (twosteps)
    wrote,      \* the calls that wrote the record
    sent,       \* the calls that sent the event
    lost        \* the calls that were first and whose event did not go out

vars == <<owner, buried, phase, found, wrote, sent, lost>>

Teams == {TeamOf[c] : c \in Calls}

TypeOK ==
    /\ owner \in Teams \cup {"none"}
    /\ buried \in BOOLEAN
    /\ phase \in [Calls -> {"asked", "looked", "first", "done", "refused"}]
    /\ found \in [Calls -> BOOLEAN]
    /\ wrote \subseteq Calls
    /\ sent \subseteq Calls
    /\ lost \subseteq Calls

Init ==
    /\ owner = "none"
    /\ buried = FALSE
    /\ phase = [c \in Calls |-> "asked"]
    /\ found = [c \in Calls |-> FALSE]
    /\ wrote = {}
    /\ sent = {}
    /\ lost = {}

\* Two steps: c looks for its team's record ...
Look(c) ==
    /\ Variant = "twosteps"
    /\ phase[c] = "asked"
    /\ phase' = [phase EXCEPT ![c] = "looked"]
    /\ found' = [found EXCEPT ![c] = owner = TeamOf[c]]
    /\ UNCHANGED <<owner, buried, wrote, sent, lost>>

\* What c takes itself for once it has written.
IsFirst(c) == IF Variant = "twosteps" THEN ~found[c] ELSE owner = "none"

\* The upsert: it makes the record or updates its own team's, and says which. Another team's it leaves alone.
Write(c) ==
    /\ phase[c] = IF Variant = "twosteps" THEN "looked" ELSE "asked"
    /\ IF owner \in {"none", TeamOf[c]}
       THEN /\ owner' = TeamOf[c]
            /\ wrote' = wrote \cup {c}
            /\ phase' = [phase EXCEPT ![c] = IF IsFirst(c) THEN "first" ELSE "done"]
       ELSE /\ phase' = [phase EXCEPT ![c] = IF Variant = "unasked" THEN "first" ELSE "refused"]
            /\ UNCHANGED <<owner, wrote>>
    /\ UNCHANGED <<buried, found, sent, lost>>

\* c sends the event, or fails to, or its control plane stops before it does.
Send(c) ==
    /\ phase[c] = "first"
    /\ phase' = [phase EXCEPT ![c] = "done"]
    /\ \/ sent' = sent \cup {c} /\ UNCHANGED lost
       \/ lost' = lost \cup {c} /\ UNCHANGED sent
    /\ UNCHANGED <<owner, buried, found, wrote>>

\* A team removes a server it had connected and whose agent never called.
Bury(t) ==
    /\ owner = "none"
    /\ owner' = t
    /\ buried' = TRUE
    /\ UNCHANGED <<phase, found, wrote, sent, lost>>

Step(c) == Look(c) \/ Write(c) \/ Send(c)

Next == (\E c \in Calls : Step(c)) \/ (\E t \in Teams : Bury(t))

Spec == Init /\ [][Next]_vars /\ \A c \in Calls : WF_vars(Step(c))

(***************************************************************************)
(* What must hold.                                                         *)
(***************************************************************************)

\* However many calls arrive at once, one at most says that the server connected.
OnceAServer == Cardinality(sent) <= 1

\* It is said for the team the server is, and never by a call that was turned away.
OnlyItsTeams == \A c \in sent : c \in wrote /\ TeamOf[c] = owner

\* Another team's call writes nothing.
AnotherTeamsWritesNothing == \A c \in wrote : TeamOf[c] = owner

\* A server that has a team stays that team's.
StaysItsTeams == [][owner # "none" => owner' = owner]_vars

\* Every call is answered, and a server that called was said to connect, but for one whose event was lost or that was
\* buried first.
SaidInTheEnd ==
    <>[](/\ \A c \in Calls : phase[c] \in {"done", "refused"}
         /\ sent # {} \/ lost # {} \/ buried)
=============================================================================
