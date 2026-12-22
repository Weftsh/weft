---------------------------- MODULE EdgeGivenBack ----------------------------
(***************************************************************************)
(* Turning a team's edge mode off (decision 0086): the provider's address  *)
(* is given back, to be handed to any other customer, only once no name of *)
(* the team can lead anyone there.                                         *)
(*                                                                         *)
(* Weft's names pass reads whether the edge is on, and publishes the names *)
(* it wants: at the edge address, or at each app's own server. The         *)
(* publisher (Cloudflare, say, whose token ran out) may be out of reach    *)
(* for a while, which ends the pass with nothing changed. A resolver goes  *)
(* on answering what it last read until a TTL has passed. The edge's own   *)
(* pass gives the address back once two TTLs have run.                     *)
(*                                                                         *)
(* Mode "correct": the two TTLs run from the first names pass that read    *)
(* the edge as off and finished, which records it; where this control      *)
(* plane publishes no names, from the edge's next pass. "timer": they run  *)
(* from when the edge was turned off. "waits": as "correct", but where no  *)
(* names are published nothing records it.                                 *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Mode,
    Publishes   \* whether this control plane publishes Weft's names

VARIABLES
    edge,       \* "on", "off" (the address still held) or "gone" (given back)
    left,       \* the edge's record says that its names have left the address
    waited,     \* two TTLs have run since what Mode counts from
    named,      \* the published names point at the address
    cached,     \* a resolver may still answer with the address
    reachable,  \* the publisher answers
    failures,   \* times it may still go out of reach
    pass        \* the names pass: "idle", or what it read: "on" or "off"

vars == <<edge, left, waited, named, cached, reachable, failures, pass>>

Init ==
    /\ edge = "on" /\ left = FALSE /\ waited = FALSE
    /\ named = Publishes /\ cached = Publishes
    /\ reachable = TRUE /\ failures = 1
    /\ pass = "idle"

TurnOff ==
    /\ edge = "on"
    /\ edge' = "off"
    /\ UNCHANGED <<left, waited, named, cached, reachable, failures, pass>>

PublisherFails ==
    /\ reachable /\ failures > 0
    /\ reachable' = FALSE /\ failures' = failures - 1
    /\ UNCHANGED <<edge, left, waited, named, cached, pass>>

PublisherReturns ==
    /\ ~reachable
    /\ reachable' = TRUE
    /\ UNCHANGED <<edge, left, waited, named, cached, failures, pass>>

NamesRead ==
    /\ Publishes /\ pass = "idle"
    /\ pass' = IF edge = "on" THEN "on" ELSE "off"
    /\ UNCHANGED <<edge, left, waited, named, cached, reachable, failures>>

\* Finished, or ended by the publisher with nothing changed. One that read the edge as off records it.
NamesPublish ==
    /\ pass # "idle"
    /\ pass' = "idle"
    /\ IF reachable
       THEN /\ named' = (pass = "on")
            /\ cached' = (cached \/ pass = "on")
            /\ left' = (left \/ (pass = "off" /\ edge = "off"))
       ELSE UNCHANGED <<named, cached, left>>
    /\ UNCHANGED <<edge, waited, reachable, failures>>

\* A resolver asks again.
Expires ==
    /\ ~named /\ cached
    /\ cached' = FALSE
    /\ UNCHANGED <<edge, left, waited, named, reachable, failures, pass>>

From == IF Mode = "timer" THEN edge = "off" ELSE left

\* Two TTLs after `From`: what was out of the names by then is out of every resolver.
TwoTtls ==
    /\ edge = "off" /\ From /\ ~waited
    /\ named \/ ~cached
    /\ waited' = TRUE
    /\ UNCHANGED <<edge, left, named, cached, reachable, failures, pass>>

EdgePass ==
    /\ edge = "off"
    /\ IF waited THEN edge' = "gone" /\ left' = left
       ELSE /\ ~Publishes /\ ~left /\ Mode # "waits"
            /\ left' = TRUE /\ edge' = edge
    /\ UNCHANGED <<waited, named, cached, reachable, failures, pass>>

Next ==
    \/ TurnOff \/ PublisherFails \/ PublisherReturns \/ NamesRead \/ NamesPublish \/ Expires \/ TwoTtls
    \/ EdgePass

Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(PublisherReturns) /\ WF_vars(NamesRead) /\ WF_vars(NamesPublish)
    /\ WF_vars(Expires) /\ WF_vars(TwoTtls) /\ WF_vars(EdgePass)

-----------------------------------------------------------------------------
TypeOK ==
    /\ edge \in {"on", "off", "gone"} /\ pass \in {"idle", "on", "off"}
    /\ {left, waited, named, cached, reachable} \subseteq BOOLEAN
    /\ failures \in 0..1

\* No name of the team, published or remembered, leads to an address that may be another customer's by now.
NobodySentToAStranger == edge = "gone" => ~named /\ ~cached

\* An address turned off is given back: until then the provider bills it.
GivenBackInTheEnd == edge = "off" ~> edge = "gone"
=============================================================================
