---------------------------- MODULE EdgeGivenBack ----------------------------
(***************************************************************************)
(* When a team's edge address (decision 0086) is let go: given back, once  *)
(* edge mode is turned off, for the provider to hand to any other          *)
(* customer; or left on the last server that carried it, which is          *)
(* destroyed once no other server can hold the address. Neither before     *)
(* the last name of the team that could lead anyone there has gone.        *)
(*                                                                         *)
(* Weft's names pass reads the edge, then whether its names belong at the  *)
(* address (the edge is on and a server holds it) or at each app's own     *)
(* server, and publishes them there. The publisher (Cloudflare, say, whose *)
(* token ran out) may be out of reach for a while, which ends the pass     *)
(* with nothing changed. A resolver goes on answering what it last read    *)
(* until a TTL has passed. The edge's own pass gives the address back once *)
(* two TTLs have run, and the last server's destroy waits for as many.     *)
(* Meanwhile that server may go quiet and come back, and another may take  *)
(* the address over and fail in its turn. What one of the team's           *)
(* productions serves may not read back for a while (a row that a newer    *)
(* release wrote, say): the pass then leaves that name where it is, and    *)
(* finishes with the names of everyone else. And the publisher may refuse  *)
(* to change a name for a while: that name too stays where it was, and the *)
(* pass finishes with the others.                                          *)
(*                                                                         *)
(* Mode "correct": the two TTLs run from the first names pass that read    *)
(* no name belonging at the address and left none there: it held none of   *)
(* the team's names back, and the publisher refused none that was there.   *)
(* It records that only of the edge as it read it; every change of the     *)
(* edge forgets the record.                                                *)
(* Where this control plane publishes no names, they run from the edge's   *)
(* next pass. "timer": they run from when the edge was turned off.         *)
(* "waits": as "correct", but where no names are published nothing records *)
(* it. "atonce": the last server is destroyed as soon as none holds the    *)
(* address. "unfenced": a names pass records it of whatever edge it finds  *)
(* as it ends. "held": one that held a name back records it all the same.  *)
(* "refused": so does one whose change of a name there was refused.        *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Mode,
    Publishes,  \* whether this control plane publishes Weft's names
    Turns       \* how many times servers may fail, come back or take over: then they settle

VARIABLES
    edge,       \* "on", "off" (the address still held) or "gone" (given back)
    holder,     \* the record: "last", "other" or "none"
    routed,     \* the server the provider routes the address to, or "none"
    last,       \* the last server: "active", "leaving" (retired, and billed) or "gone"
    turns,      \* changes to servers still to come
    cut,        \* the last server went as a name still led to it
    left,       \* the edge's record says that no name has been at the address since
    waited,     \* two TTLs have run since what Mode counts from
    named,      \* a published name points at the address
    cached,     \* a resolver may still answer with the address
    reachable,  \* the publisher answers
    failures,   \* times it may still go out of reach
    pass,       \* the names pass: "idle", "read" (it has read the edge), or where it publishes: "at", "away" or "held"
    unread,     \* what a production of the team serves does not read back
    misreads,   \* times that may still begin
    refusing,   \* the publisher refuses to change one of the team's names, and takes the others
    refusals,   \* times that may still begin
    saw         \* the names pass read an edge with no name at its address, which stands as it read it

serverVars == <<holder, routed, last, turns, cut>>
rowVars == <<unread, misreads>>
refusalVars == <<refusing, refusals>>
namesVars == <<named, cached, reachable, failures, pass, rowVars, refusalVars>>
vars == <<edge, serverVars, left, waited, namesVars, saw>>

Init ==
    /\ edge = "on" /\ holder = "last" /\ routed = "last" /\ last = "active"
    /\ turns = Turns /\ cut = FALSE
    /\ left = FALSE /\ waited = FALSE
    /\ named = Publishes /\ cached = Publishes
    /\ reachable = TRUE /\ failures = 1
    /\ pass = "idle" /\ saw = FALSE
    /\ unread = FALSE /\ misreads = 1
    /\ refusing = FALSE /\ refusals = 1

\* Whether the team's names belong at the address.
At == edge = "on" /\ holder # "none"

\* Every change of the record: the names are no longer known to have left, and a pass under way read another one.
Changed ==
    /\ left' = FALSE /\ waited' = FALSE
    /\ saw' = (saw /\ Mode = "unfenced")

TurnOff ==
    /\ edge = "on"
    /\ edge' = "off"
    /\ Changed
    /\ UNCHANGED <<serverVars, namesVars>>

-----------------------------------------------------------------------------
(* Servers, as the edge's own pass writes them in and out *)

Holds(server) ==
    /\ edge = "on" /\ holder # server
    /\ holder' = server
    /\ Changed
    /\ UNCHANGED <<edge, routed, last, cut, namesVars>>

\* The last server goes quiet or comes back, and another takes the address or fails.
Turn ==
    /\ turns > 0 /\ turns' = turns - 1
    /\ \/ holder # "none" /\ Holds("none")
       \/ last = "active" /\ holder = "none" /\ Holds("last")
       \/ Holds("other")

\* A person removes the last server, or the autoscaler does.
Retire ==
    /\ last = "active"
    /\ last' = "leaving"
    /\ UNCHANGED <<edge, holder, routed, turns, cut, left, waited, namesVars, saw>>

LetsGo ==
    /\ last = "leaving" /\ holder = "last"
    /\ Holds("none") /\ UNCHANGED turns

Route ==
    /\ edge = "on" /\ holder # "none" /\ routed # holder
    /\ routed' = holder
    /\ UNCHANGED <<edge, holder, last, turns, cut, left, waited, namesVars, saw>>

\* Whether the last server may go, by the edge: it is not named, and the address is routed elsewhere or leads nobody.
Free ==
    \/ edge = "gone"
    \/ /\ holder # "last"
       /\ routed # "last" \/ (holder = "none" /\ (waited \/ Mode = "atonce"))

Destroy ==
    /\ last = "leaving" /\ Free
    /\ last' = "gone"
    /\ routed' = IF routed = "last" THEN "none" ELSE routed
    /\ cut' = (cut \/ (routed = "last" /\ (named \/ cached)))
    /\ UNCHANGED <<edge, holder, turns, left, waited, namesVars, saw>>

-----------------------------------------------------------------------------
(* The names *)

PublisherFails ==
    /\ reachable /\ failures > 0
    /\ reachable' = FALSE /\ failures' = failures - 1
    /\ UNCHANGED <<edge, serverVars, left, waited, named, cached, pass, rowVars, refusalVars, saw>>

PublisherReturns ==
    /\ ~reachable
    /\ reachable' = TRUE
    /\ UNCHANGED <<edge, serverVars, left, waited, named, cached, failures, pass, rowVars, refusalVars, saw>>

NamesRead ==
    /\ Publishes /\ pass = "idle"
    /\ pass' = "read" /\ saw' = ~At
    /\ UNCHANGED <<edge, serverVars, left, waited, named, cached, reachable, failures, rowVars, refusalVars>>

NamesWant ==
    /\ pass = "read"
    /\ pass' = IF unread THEN "held" ELSE IF At THEN "at" ELSE "away"
    /\ UNCHANGED <<edge, serverVars, left, waited, named, cached, reachable, failures, rowVars, refusalVars, saw>>

\* Whether a name is at the address once the pass has finished. One refused stays where it was, there or elsewhere.
StillThere(at) ==
    CASE pass = "held" -> at = named
      [] pass = "at" -> at \in {TRUE, named \/ ~refusing}
      [] pass = "away" -> at = (named /\ refusing)

\* Finished, or ended by the publisher with nothing changed. One that saw no name belong there records it, unless it held
\* one back, which is where it was, or one that was there was refused.
NamesPublish ==
    /\ pass \in {"at", "away", "held"}
    /\ pass' = "idle" /\ saw' = FALSE
    /\ IF reachable
       THEN /\ named' \in BOOLEAN /\ StillThere(named')
            /\ cached' = (cached \/ named')
            /\ left' = (left \/ (saw /\ ~At /\ edge # "gone"
                                /\ (pass # "held" \/ Mode = "held")
                                /\ (pass # "away" \/ ~named' \/ Mode = "refused")))
       ELSE UNCHANGED <<named, cached, left>>
    /\ UNCHANGED <<edge, serverVars, waited, reachable, failures, rowVars, refusalVars>>

RowUnread ==
    /\ Publishes /\ ~unread /\ misreads > 0
    /\ unread' = TRUE /\ misreads' = misreads - 1
    /\ UNCHANGED <<edge, serverVars, left, waited, named, cached, reachable, failures, pass, refusalVars, saw>>

\* Somebody mends it, or the newer release is back.
RowReads ==
    /\ unread
    /\ unread' = FALSE
    /\ UNCHANGED <<edge, serverVars, left, waited, named, cached, reachable, failures, pass, misreads, refusalVars, saw>>

\* The publisher's token loses the right to one of the domains, say.
Refuses ==
    /\ Publishes /\ ~refusing /\ refusals > 0
    /\ refusing' = TRUE /\ refusals' = refusals - 1
    /\ UNCHANGED <<edge, serverVars, left, waited, named, cached, reachable, failures, pass, rowVars, saw>>

Takes ==
    /\ refusing
    /\ refusing' = FALSE
    /\ UNCHANGED <<edge, serverVars, left, waited, named, cached, reachable, failures, pass, rowVars, refusals, saw>>

\* A resolver asks again.
Expires ==
    /\ ~named /\ cached
    /\ cached' = FALSE
    /\ UNCHANGED <<edge, serverVars, left, waited, named, reachable, failures, pass, rowVars, refusalVars, saw>>

From == left \/ (Mode = "timer" /\ edge = "off")

\* Two TTLs after `From`: what was out of the names by then is out of every resolver.
TwoTtls ==
    /\ edge # "gone" /\ From /\ ~waited
    /\ named \/ ~cached
    /\ waited' = TRUE
    /\ UNCHANGED <<edge, serverVars, left, namesVars, saw>>

EdgePass ==
    /\ edge # "gone"
    /\ IF edge = "off" /\ waited
       THEN edge' = "gone" /\ routed' = "none" /\ left' = left
       ELSE /\ ~Publishes /\ ~At /\ ~left /\ Mode # "waits"
            /\ left' = TRUE /\ UNCHANGED <<edge, routed>>
    /\ UNCHANGED <<holder, last, turns, cut, waited, namesVars, saw>>

Next ==
    \/ TurnOff \/ Turn \/ Retire \/ LetsGo \/ Route \/ Destroy
    \/ PublisherFails \/ PublisherReturns \/ NamesRead \/ NamesWant \/ NamesPublish
    \/ RowUnread \/ RowReads \/ Refuses \/ Takes \/ Expires \/ TwoTtls \/ EdgePass

Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(LetsGo) /\ WF_vars(Route) /\ WF_vars(Destroy)
    /\ WF_vars(PublisherReturns) /\ WF_vars(NamesRead) /\ WF_vars(NamesWant) /\ WF_vars(NamesPublish)
    /\ WF_vars(RowReads) /\ WF_vars(Takes) /\ WF_vars(Expires) /\ WF_vars(TwoTtls) /\ WF_vars(EdgePass)

-----------------------------------------------------------------------------
TypeOK ==
    /\ edge \in {"on", "off", "gone"} /\ last \in {"active", "leaving", "gone"}
    /\ holder \in {"last", "other", "none"} /\ routed \in {"last", "other", "none"}
    /\ pass \in {"idle", "read", "at", "away", "held"}
    /\ {cut, left, waited, named, cached, reachable, unread, refusing, saw} \subseteq BOOLEAN
    /\ failures \in 0..1 /\ misreads \in 0..1 /\ refusals \in 0..1 /\ turns \in 0..Turns

\* No name of the team, published or remembered, leads to an address that may be another customer's by now.
NobodySentToAStranger == edge = "gone" => ~named /\ ~cached

\* The last server is not destroyed while a name, published or remembered, leads a visitor to it.
NobodyCutOff == ~cut

\* An address turned off is given back: until then the provider bills it.
GivenBackInTheEnd == edge = "off" ~> edge = "gone"

\* The last server is destroyed in the end: until then the provider bills it too.
LastGoesInTheEnd == last = "leaving" ~> last = "gone"
=============================================================================
