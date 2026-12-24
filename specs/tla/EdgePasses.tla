----------------------------- MODULE EdgePasses -----------------------------
(***************************************************************************)
(* One plain request at the routers of a team's servers (decisions 0086    *)
(* and 0167; `to_pass` in bins/router/src/edge.rs, `connect` in            *)
(* bins/router/src/hopped.rs), sent by a visitor or an app on one of them. *)
(*                                                                         *)
(* Each router acts on its own routing table: where the app that is asked  *)
(* for runs, and which servers' routers have said their key. A router      *)
(* reads the newest table when it does, so any two may disagree while the  *)
(* app moves and keys are said. It sends a request on over the channel     *)
(* between routers when it has a key and its table lists the other's, and  *)
(* over plain HTTP otherwise. A plain request from another server's        *)
(* address was sent by its router or by an app there, and nothing in it    *)
(* says which. (Every server here is one the others' tables say forwards   *)
(* to them.)                                                               *)
(*                                                                         *)
(* An authority's challenge is not modelled: routers ask one another for   *)
(* its answer over plain HTTP even where they have the channel, so         *)
(* `to_pass` takes each from an edge server's address for a router's and   *)
(* never comes to the rule below. The test that holds it to that is        *)
(* answers_a_challenge_another_edge_servers_router_asks_for_whosever_      *)
(* turn_it_is, in bins/router/src/edge_apps_tests.rs. One that another     *)
(* router marked as sent on goes no further from whatever address it came, *)
(* since the home of a spread that asks may be no edge server: it is       *)
(* answered where it lands, or not found there. The test of that is        *)
(* answers_a_challenge_marked_as_sent_on_where_it_lands_whoever_sent_it,   *)
(* in the same file.                                                       *)
(*                                                                         *)
(* Mode "careful": a plain request from another server's address is taken  *)
(* for an app's, and passed on, only where this router would itself reach  *)
(* that server over the channel; else for one its router passed on, which  *)
(* goes no further. "address": every one is taken for a router's.          *)
(* "listed": it is taken for an app's once this router's table lists the   *)
(* other's key, though this router may have none. "never": always for an   *)
(* app's.                                                                  *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Servers,
    Keyed,      \* those whose router has a key; the others run a release from before keys
    Moves,      \* how often the app may move
    Visitor,    \* whoever asks from an address that is no server's
    Mode

VARIABLES
    runs,       \* the server the app runs on
    said,       \* the servers whose router's key the control plane was told
    table,      \* each router's table: where the app runs, and the keys it lists
    at,         \* the server the request is at
    from,       \* the server it came from
    how,        \* "unsent", "plain", "channel", or how it ended: "served", "notfound", "refused"
    passes,     \* how often each server passed it on
    again,      \* it was passed on by a router that could tell another router had passed it on
    settled,    \* every table was the newest when it was sent, and has been since
    moves

vars == <<runs, said, table, at, from, how, passes, again, settled, moves>>

Newest == [to |-> runs, keys |-> said]
Travels == how \in {"plain", "channel"}
Ended == how \in {"served", "notfound", "refused"}
Most == 2 * Cardinality(Servers)

Init ==
    /\ runs \in Servers /\ said = {}
    /\ table = [s \in Servers |-> [to |-> runs, keys |-> {}]]
    /\ at = Visitor /\ from = Visitor
    /\ how = "unsent" /\ passes = [s \in Servers |-> 0] /\ again = FALSE /\ settled = FALSE /\ moves = Moves

-----------------------------------------------------------------------------
(* The control plane, and each router reading its table: what they do once the request has ended changes nothing *)

Move ==
    /\ ~Ended /\ moves > 0 /\ moves' = moves - 1
    /\ runs' \in Servers \ {runs} /\ settled' = FALSE
    /\ UNCHANGED <<said, table, at, from, how, passes, again>>

Say(s) ==
    /\ ~Ended /\ s \in Keyed \ said
    /\ said' = said \cup {s} /\ settled' = FALSE
    /\ UNCHANGED <<runs, table, at, from, how, passes, again, moves>>

Read(s) ==
    /\ ~Ended /\ table[s] # Newest
    /\ table' = [table EXCEPT ![s] = Newest]
    /\ UNCHANGED <<runs, said, at, from, how, passes, again, settled, moves>>

-----------------------------------------------------------------------------
(* The request *)

\* A visitor, or an app on `from`, asks for the public name, which leads to `at`.
Ask ==
    /\ how = "unsent" /\ how' = "plain"
    /\ at' \in Servers /\ from' \in {Visitor} \cup (Servers \ {at'})
    /\ settled' = (\A s \in Servers : table[s] = Newest)
    /\ UNCHANGED <<runs, said, table, passes, again, moves>>

ByChannel(s, t) == s \in Keyed /\ t \in table[s].keys

\* Whether the router at `at` takes the request for one another router passed on.
Passed ==
    \/ how = "channel"
    \/ from # Visitor /\
       CASE Mode = "careful" -> ~ByChannel(at, from)
         [] Mode = "address" -> TRUE
         [] Mode = "listed" -> from \notin table[at].keys
         [] Mode = "never" -> FALSE

\* A router lets the channel be opened only by a server whose key its table lists.
Refused == how = "channel" /\ from \notin table[at].keys

Answer ==
    /\ Travels
    /\ Refused \/ table[at].to = at \/ Passed
    /\ how' = IF Refused THEN "refused" ELSE IF table[at].to = at THEN "served" ELSE "notfound"
    /\ UNCHANGED <<runs, said, table, at, from, passes, again, settled, moves>>

PassOn ==
    /\ Travels /\ ~Refused /\ table[at].to # at /\ ~Passed
    /\ passes[at] < Most    \* enough to see it go round
    /\ LET byRouter == \E s \in Servers : passes[s] > 0
       IN  again' = (again \/ (byRouter /\ (how = "channel" \/ from \notin said \/ at \notin Keyed)))
    /\ passes' = [passes EXCEPT ![at] = @ + 1]
    /\ how' = IF ByChannel(at, table[at].to) THEN "channel" ELSE "plain"
    /\ from' = at /\ at' = table[at].to
    /\ UNCHANGED <<runs, said, table, settled, moves>>

Next == Move \/ (\E s \in Servers : Say(s) \/ Read(s)) \/ Ask \/ Answer \/ PassOn

Spec == Init /\ [][Next]_vars /\ WF_vars(Ask) /\ WF_vars(Answer) /\ WF_vars(PassOn)

-----------------------------------------------------------------------------
TypeOK ==
    /\ runs \in Servers /\ said \subseteq Keyed
    /\ table \in [Servers -> [to : Servers, keys : SUBSET Keyed]]
    /\ {at, from} \subseteq Servers \cup {Visitor} /\ again \in BOOLEAN
    /\ how \in {"unsent", "plain", "channel", "served", "notfound", "refused"}
    /\ passes \in [Servers -> 0..Most]

\* What came over the channel, or from a server that has said no key, or to a router with no key, is never passed on
\* again once a router passed it on.
NeverPassedOnAgain == ~again

\* No router passes the same request on twice, whatever their tables say.
NeverRound == \A s \in Servers : passes[s] <= 1

\* Between servers whose routers have said their keys, with every table the newest, a request is answered by the server
\* the app it asks for runs on, whoever sent it.
AnsweredWhereItRuns == how \in {"notfound", "refused"} => ~(settled /\ said = Servers)

\* Every request is answered in the end.
Ends == <>Ended
=============================================================================
