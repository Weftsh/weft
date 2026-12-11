------------------------------- MODULE InstallKey -------------------------------
(***************************************************************************)
(* A server's install key (decision 0180; crates/domain/src/install_key.rs) *)
(*                                                                         *)
(* An install (a cloud server's user data, an SSH install, the install     *)
(* script) carries an install key, stamped with when it was made. The      *)
(* agent's first call with it is answered with the server's own key, which *)
(* the agent keeps and calls with from then on. The store keeps two marks  *)
(* per server: `used`, the newest install key it has accepted, and         *)
(* `sealed`, the newest of those the server's own key has been used since. *)
(* An install key is accepted while it is newer than `sealed`; a call with *)
(* the own key moves `sealed` up to `used`.                                *)
(*                                                                         *)
(* Anyone who reads the install (user data, the install's file) holds a    *)
(* copy of its key: the thief. Answers can be lost, and an install made    *)
(* again (a person installing the server again) restarts the agent with a  *)
(* new install key while its old requests may still be served.             *)
(*                                                                         *)
(* Mode "correct" is the design. "spend" spends an install key the moment  *)
(* it is accepted; "now" seals up to the newest install made rather than   *)
(* the newest used; "never" lets the own key seal nothing.                 *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Installs,   \* how many times the server is installed
    Losses,     \* how many answers may be lost
    Thief,      \* whether someone holds a copy of every install key made
    Mode

Own == 0                          \* the key a request carries: 0 the own key, else an install key's stamp
Keys == 0..Installs

VARIABLES
    latest,     \* the stamp of the newest install made (each install is newer than the one before)
    holds,      \* the key the agent calls with: Own, or the stamp of its install key
    handing,    \* an answer handing the own key is on its way to the agent
    requests,   \* requests on their way: [from, key, after] (after: the install the agent was on when it sent it)
    used,       \* the store: the newest install key it has accepted (0: none)
    sealed,     \* the store: the newest install key the own key has been used since (0: none)
    thiefOwn,   \* the thief has been handed the own key
    thiefIn,    \* an install key of the thief's has been accepted
    ownUsed,    \* the newest install the agent called with its own key after, as the store served it
    lost,       \* answers lost so far
    breach,     \* an install key no newer than `ownUsed` was accepted
    stale       \* a request the agent sent before it was installed again moved `sealed` once the new one was in use

vars == <<latest, holds, handing, requests, used, sealed, thiefOwn, thiefIn, ownUsed, lost, breach, stale>>

Max(a, b) == IF a >= b THEN a ELSE b

Init ==
    /\ latest = 1
    /\ holds = 1
    /\ handing = FALSE
    /\ requests = {}
    /\ used = 0
    /\ sealed = 0
    /\ thiefOwn = FALSE
    /\ thiefIn = FALSE
    /\ ownUsed = 0
    /\ lost = 0
    /\ breach = FALSE
    /\ stale = FALSE

\* Installed again: the agent restarts with the new install's key and its kept own key removed; answers to the
\* old process are gone, its requests on their way are still served.
Install ==
    /\ latest < Installs
    /\ latest' = latest + 1
    /\ holds' = latest + 1
    /\ handing' = FALSE
    /\ UNCHANGED <<requests, used, sealed, thiefOwn, thiefIn, ownUsed, lost, breach, stale>>

AgentCalls ==
    /\ requests' = requests \cup {[from |-> "agent", key |-> holds, after |-> latest]}
    /\ UNCHANGED <<latest, holds, handing, used, sealed, thiefOwn, thiefIn, ownUsed, lost, breach, stale>>

\* The thief calls with any install key made so far, or with the own key once it was handed it.
ThiefCalls(k) ==
    /\ Thief
    /\ \/ k \in 1..latest
       \/ k = Own /\ thiefOwn
    /\ requests' = requests \cup {[from |-> "thief", key |-> k, after |-> latest]}
    /\ UNCHANGED <<latest, holds, handing, used, sealed, thiefOwn, thiefIn, ownUsed, lost, breach, stale>>

Accepts(k) == sealed < k

\* An install key served: accepted while newer than `sealed`, and answered with the own key.
ServeInstall(r) ==
    /\ r \in requests
    /\ r.key # Own
    /\ requests' = requests \ {r}
    /\ IF Accepts(r.key)
       THEN /\ used' = Max(used, r.key)
            /\ sealed' = IF Mode = "spend" THEN Max(sealed, r.key) ELSE sealed
            /\ breach' = (breach \/ r.key <= ownUsed)
            /\ thiefIn' = (thiefIn \/ r.from = "thief")
            /\ thiefOwn' = (thiefOwn \/ r.from = "thief")
            \* The answer reaches an agent still on that install, or is lost with the process that sent it.
            /\ handing' = (handing \/ (r.from = "agent" /\ r.after = latest))
       ELSE UNCHANGED <<used, sealed, breach, thiefIn, thiefOwn, handing>>
    /\ UNCHANGED <<latest, holds, ownUsed, lost, stale>>

\* The own key served: always answered (it is checked by its signature alone), and it seals.
ServeOwn(r) ==
    /\ r \in requests
    /\ r.key = Own
    /\ requests' = requests \ {r}
    /\ sealed' = CASE Mode = "never" -> sealed
                   [] Mode = "now" -> Max(sealed, latest)
                   [] OTHER -> Max(sealed, used)
    /\ ownUsed' = IF r.from = "agent" THEN Max(ownUsed, r.after) ELSE ownUsed
    /\ stale' = (stale \/ (r.from = "agent" /\ r.after < latest /\ sealed' # sealed))
    /\ UNCHANGED <<latest, holds, handing, used, thiefOwn, thiefIn, lost, breach>>

\* The agent keeps the own key it was handed and calls with it from then on.
Deliver ==
    /\ handing
    /\ handing' = FALSE
    /\ holds' = Own
    /\ UNCHANGED <<latest, requests, used, sealed, thiefOwn, thiefIn, ownUsed, lost, breach, stale>>

Lose ==
    /\ handing
    /\ lost < Losses
    /\ handing' = FALSE
    /\ lost' = lost + 1
    /\ UNCHANGED <<latest, holds, requests, used, sealed, thiefOwn, thiefIn, ownUsed, breach, stale>>

Next ==
    \/ Install
    \/ AgentCalls
    \/ \E k \in Keys : ThiefCalls(k)
    \/ \E r \in requests : ServeInstall(r) \/ ServeOwn(r)
    \/ Deliver
    \/ Lose

Spec == Init /\ [][Next]_vars
    /\ WF_vars(AgentCalls)
    /\ WF_vars(Deliver)
    /\ \A r \in [from : {"agent", "thief"}, key : Keys, after : 1..Installs] :
        WF_vars(ServeInstall(r) \/ ServeOwn(r))

TypeOK ==
    /\ latest \in 1..Installs
    /\ holds \in Keys
    /\ handing \in BOOLEAN
    /\ requests \subseteq [from : {"agent", "thief"}, key : Keys, after : 1..Installs]
    /\ used \in Keys /\ sealed \in Keys
    /\ thiefOwn \in BOOLEAN /\ thiefIn \in BOOLEAN
    /\ ownUsed \in Keys
    /\ lost \in 0..Losses
    /\ breach \in BOOLEAN
    /\ stale \in BOOLEAN

\* Once the agent has called with its own key after an install, no install key from then or before is accepted:
\* whoever reads the install afterwards holds a key that opens nothing.
DeadOnceOwnUsed == ~breach

\* The agent is never refused its install key unless the thief got in first, or, with the server installed again,
\* the old agent's own key was used after the new one's install key was accepted and that answer was lost. A lost
\* answer alone never locks it out, nor an install made again alone; the corner case is undone by installing again.
Cornered == stale /\ lost > 0

NoLockoutWithoutThief ==
    (holds # Own /\ holds = latest /\ ~Accepts(holds) /\ ~handing) => (thiefIn \/ Cornered)

\* Unless the thief gets in or the corner case above happens, the agent ends up calling with its own key, and its
\* install key sealed.
GetsIn == [](~thiefIn /\ ~Cornered) => <>[](holds = Own /\ sealed = used /\ used = latest)
=============================================================================
