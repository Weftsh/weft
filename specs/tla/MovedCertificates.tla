------------------------- MODULE MovedCertificates -------------------------
(***************************************************************************)
(* Which server a visitor of a moving app is led to, so that none arrives  *)
(* where there is no certificate for it (decisions 0071 and 0086). The     *)
(* server the app leaves, Old, has its certificate; the one it moves to,   *)
(* New, asks for one once its table says the app has arrived.              *)
(*                                                                         *)
(* A visitor comes to the edge address, whose holder passes the connection *)
(* on whole, or without an edge to a server that Weft's names give. Both   *)
(* lead to Old until the move is led (`led_at`): once after the switch, as *)
(* soon as New has the certificate, or Old's agent has gone quiet, or 24   *)
(* hours are over. Old ends the TLS itself and serves the app, holds the   *)
(* request, or forwards it over the channel between routers, which needs   *)
(* no certificate at New. The move is over, and Old forgets the app, ten   *)
(* minutes after both the lead and the names' move. By then every router   *)
(* that is told anything has read a table from after the lead, and every   *)
(* resolver has forgotten what the names said before they moved.           *)
(*                                                                         *)
(* New takes the channel only from the routers whose keys its table lists, *)
(* and refuses any other once the request is on its way: the visitor is    *)
(* then told that New is not answering. So its table lists Old from the    *)
(* booking on, as Old may read the switch before New does, until the move  *)
(* is over. A server that holds the edge address is always listed.         *)
(*                                                                         *)
(* A challenge, from the authority or from anybody who opens its path,     *)
(* goes the way a visitor goes, and from Old on to New. New answers it or  *)
(* says it cannot. As the holder it passes on what comes from outside      *)
(* before it looks for an answer, and what Old sent it never, whatever its *)
(* table says: that table may be from before the switch.                   *)
(*                                                                         *)
(* Quiet is not dead: Old's agent may be cut off while its router serves   *)
(* on by the last table it read, and may come back. The move is led all    *)
(* the same: that table may be from before the switch, and then Old would  *)
(* hold every visitor and answer no challenge.                             *)
(*                                                                         *)
(* The control plane knows Old's certificate by Old's word alone, which    *)
(* names no host of an app that Old is handing over: its router holds that *)
(* app's requests. So the last word heard at the switch says nothing of    *)
(* the app, though Old has its certificate, until Old has read the switch  *)
(* and said so. A word that names nothing leads no move until Old has had  *)
(* the time for that.                                                      *)
(*                                                                         *)
(* The DNS provider may refuse to change Weft's names for a while. A names *)
(* pass then finishes with the names where they were, and records nothing: *)
(* the ten minutes run from a pass that leaves none of them at Old.        *)
(*                                                                         *)
(* A visitor's connection takes no steps of its own: the claims say of     *)
(* every state where one that comes now ends up. The 24 hours may pass at  *)
(* any moment after the switch, or never: each claim says which it takes.  *)
(*                                                                         *)
(* Mode "correct" is that. "placed": visitors are led to where the app is  *)
(* placed. "holder": New, holding the address, answers for the app from    *)
(* the booking on. "ended": the ten minutes run from the names' move       *)
(* alone, which a pass records though the move is not led. "quiet": a      *)
(* quiet Old leads nothing on. "endless": there are no 24 hours. "reread": *)
(* a names pass records by a lead it reads after it has published.         *)
(* "bounced": New passes a challenge it cannot answer back to Old.         *)
(* "unnamed": a word of Old's that names nothing leads the move at once.   *)
(* "unlisted": New's table lists Old from the switch on, not before,       *)
(* unless New holds the edge address. "kept": a names pass records that    *)
(* the names have moved though the provider refused to move them.          *)
(*                                                                         *)
(* Left out: the steps before the switch, a cancelled move, New's start    *)
(* and its death (`Moves.tla`); the times between refused orders           *)
(* (`CertificateOrders.tla`, and `EdgeCertificates.tla` of #479); the edge *)
(* address moving at the same time, so an Old that dies as its holder      *)
(* leaves it there (`EdgeAddress.tla`); names passes that cross            *)
(* (`Names.tla`); wildcards; renewals; a holder cut off from the control   *)
(* plane for longer than ten minutes; a custom domain on Old's own         *)
(* address, which Old forwards for good; routers with no channel between   *)
(* them; and an Old that never says anything of a certificate, whose move  *)
(* is led a minute after its switch.                                       *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Old, New, Third,
    None,
    Holders,    \* where the edge address may be: servers, or None for no edge
    Mode

VARIABLES
    edge,       \* the server that holds the edge address, or None
    stage,      \* the move, as the control plane has it
    table,      \* the stage each server's router last read
    old,        \* Old: "calls", "cut" (its router alone works), "back" (calls again), "dead"
    day,        \* 24 hours have passed since the booking
    named,      \* Old's last word names its certificate for the app
    names,      \* without an edge, the server Weft's names give
    seen,       \* and those a resolver may still give
    takes,      \* the DNS provider takes a change of them
    pass,       \* a names pass: "idle", "read", "published", or "refused": it finished with the names where they were
    knew,       \* the stage it read
    moved,      \* it is recorded that the names have moved (`names_at`)
    cert,       \* New has a certificate
    ordering,   \* New has asked the authority for one
    willing,    \* the authority gives one to whoever answers its challenge
    asked,      \* the server a challenge is at, or None
    from,       \* the server that passed it there, or None
    sent        \* how often each server was passed it by another

move == <<stage, day, named>>
zone == <<names, seen, takes, pass, knew, moved>>
order == <<cert, ordering, willing>>
challenge == <<asked, from, sent>>
vars == <<edge, move, table, old, zone, order, challenge>>

Servers == {Old, New, Third}
Stages == {"none", "booked", "switched", "led", "done"}
Hears(s) == s # Old \/ old \in {"calls", "back"}

\* Where visitors are led at a stage.
Leads(at) ==
    IF at \in {"led", "done"} \/ (Mode = "placed" /\ at = "switched") THEN New ELSE Old

\* Where the holder leads: itself, or the server it passes a connection on to. Old answers for as long as it forwards.
HolderLeads(s) ==
    CASE s = Old /\ table[s] # "done" -> Old
      [] s = New /\ Mode = "holder" /\ table[s] # "none" -> New
      [] OTHER -> Leads(table[s])

Doors == IF edge = None THEN seen ELSE {edge}
EndsAt(door) == IF edge = None THEN door ELSE HolderLeads(door)

Init ==
    /\ edge \in Holders /\ stage = "none" /\ table = [s \in Servers |-> "none"]
    /\ old = "calls" /\ day = FALSE /\ named = TRUE
    /\ names = Old /\ seen = {Old} /\ takes \in {TRUE, edge # None} /\ pass = "idle" /\ knew = "none" /\ moved = FALSE
    /\ cert = FALSE /\ ordering = FALSE /\ willing \in BOOLEAN
    /\ asked = None /\ from = None /\ sent = [s \in Servers |-> 0]

(* ------------------------------- the move -------------------------------- *)

Book ==
    /\ stage = "none" /\ stage' = "booked"
    /\ UNCHANGED <<edge, day, named, table, old, zone, order, challenge>>

\* New has staged the build and Old has stopped the app, each by a table that has the move.
Switch ==
    /\ stage = "booked" /\ table[Old] = "booked" /\ table[New] = "booked"
    /\ stage' = "switched"
    /\ UNCHANGED <<edge, day, named, table, old, zone, order, challenge>>

Lead ==
    /\ stage = "switched"
    /\ \/ cert /\ named
       \/ ~named /\ Mode = "unnamed"
       \/ ~Hears(Old) /\ Mode # "quiet"
       \/ day /\ Mode # "endless"
    /\ stage' = "led"
    /\ UNCHANGED <<edge, day, named, table, old, zone, order, challenge>>

DayOver ==
    /\ stage \in {"switched", "led"} /\ ~day /\ day' = TRUE
    /\ UNCHANGED <<edge, stage, named, table, old, zone, order, challenge>>

\* Old's agent says what its router has: nothing of the app while its table has it leaving.
Says ==
    /\ Hears(Old) /\ named # (table[Old] # "booked") /\ named' = ~named
    /\ UNCHANGED <<edge, stage, day, table, old, zone, order, challenge>>

\* Ten minutes after the lead and the names' move.
End ==
    /\ stage = "led" \/ (Mode = "ended" /\ stage = "switched")
    /\ moved /\ (edge = None => seen = {names})
    /\ \A s \in {Old, New, edge} \ {None} : Hears(s) => table[s] = stage
    /\ stage' = "done"
    /\ UNCHANGED <<edge, day, named, table, old, zone, order, challenge>>

(* ------------------------------ the servers ------------------------------ *)

Read(s) ==
    /\ s \in {Old, New, edge} /\ Hears(s) /\ table[s] # stage
    /\ table' = [table EXCEPT ![s] = stage]
    /\ UNCHANGED <<edge, move, old, zone, order, challenge>>

Falls(how) ==
    /\ stage \in {"switched", "led"} /\ old # how
    /\ CASE how = "cut" -> old = "calls"
         [] how = "back" -> old = "cut"
         [] how = "dead" -> TRUE
    /\ old' = how
    /\ UNCHANGED <<edge, move, table, zone, order, challenge>>

(* ------------------------------- the names ------------------------------- *)

PassReads ==
    /\ pass = "idle" /\ stage # "done"
    /\ ~moved \/ (edge = None /\ names # Leads(stage))
    /\ pass' = "read" /\ knew' = stage
    /\ UNCHANGED <<edge, move, table, old, names, seen, takes, moved, order, challenge>>

Publish ==
    /\ pass = "read"
    /\ LET to == IF edge = None THEN Leads(knew) ELSE names
       IN IF takes \/ to = names
          THEN pass' = "published" /\ names' = to /\ seen' = seen \cup {to}
          ELSE pass' = "refused" /\ UNCHANGED <<names, seen>>
    /\ UNCHANGED <<edge, move, table, old, takes, knew, moved, order, challenge>>

Record ==
    /\ pass \in {"published", "refused"} /\ pass' = "idle"
    /\ moved' = (moved \/ CASE pass = "refused" /\ Mode # "kept" -> FALSE
                            [] Mode = "reread" -> stage = "led"
                            [] Mode \in {"ended", "placed"} -> knew \in {"switched", "led"}
                            [] OTHER -> knew = "led")
    /\ knew' = "none"
    /\ UNCHANGED <<edge, move, table, old, names, seen, takes, order, challenge>>

\* It refuses for a while from the start: the names have nothing to change before the move is led.
Takes ==
    /\ ~takes /\ takes' = TRUE
    /\ UNCHANGED <<edge, move, table, old, names, seen, pass, knew, moved, order, challenge>>

\* A minute after the names changed no resolver gives the old answer.
Forget ==
    /\ seen # {names} /\ seen' = {names}
    /\ UNCHANGED <<edge, move, table, old, names, takes, pass, knew, moved, order, challenge>>

(* ---------------------------- the certificate ---------------------------- *)

Order ==
    /\ ~cert /\ ~ordering /\ table[New] \in {"switched", "led", "done"} /\ ordering' = TRUE
    /\ UNCHANGED <<edge, move, table, old, zone, cert, willing, challenge>>

\* The authority refuses for as long as it likes, and may never stop.
Relents ==
    /\ ~willing /\ willing' = TRUE
    /\ UNCHANGED <<edge, move, table, old, zone, cert, ordering, challenge>>

Ask ==
    /\ asked = None /\ ~cert /\ stage # "none"
    /\ asked' \in Doors /\ from' = None /\ sent' = [s \in Servers |-> 0]
    /\ UNCHANGED <<edge, move, table, old, zone, order>>

Answers == asked = New /\ ordering

\* Where the router it is at passes it on to, or None where it ends.
PassedTo ==
    CASE asked = Old /\ old = "dead" -> None
      [] asked = edge /\ from = None /\ HolderLeads(edge) # edge -> HolderLeads(edge)
      [] asked = Old /\ table[Old] \in {"switched", "led"} -> New
      [] asked = New /\ ~ordering /\ Mode = "bounced" -> Old
      [] OTHER -> None

PassOn ==
    /\ asked # None /\ PassedTo # None /\ sent[PassedTo] < 2    \* enough to see it go round
    /\ asked' = PassedTo /\ from' = asked
    /\ sent' = [sent EXCEPT ![PassedTo] = @ + 1]
    /\ UNCHANGED <<edge, move, table, old, zone, order>>

\* It is answered, or nobody could: then the order, if there is one, is refused.
Settle ==
    /\ asked # None /\ PassedTo = None
    /\ cert' = (Answers /\ willing) /\ ordering' = FALSE
    /\ asked' = None /\ from' = None /\ sent' = [s \in Servers |-> 0]
    /\ UNCHANGED <<edge, move, table, old, zone, willing>>

Next ==
    \/ Book \/ Switch \/ Lead \/ DayOver \/ Says \/ End
    \/ \E s \in Servers : Read(s)
    \/ \E how \in {"cut", "back", "dead"} : Falls(how)
    \/ PassReads \/ Publish \/ Record \/ Takes \/ Forget
    \/ Order \/ Relents \/ Ask \/ PassOn \/ Settle

Fairness ==
    /\ WF_vars(Switch) /\ WF_vars(Lead) /\ WF_vars(Says) /\ WF_vars(End) /\ \A s \in Servers : WF_vars(Read(s))
    /\ WF_vars(PassReads) /\ WF_vars(Publish) /\ WF_vars(Record) /\ WF_vars(Takes) /\ WF_vars(Forget)
    /\ WF_vars(Order) /\ WF_vars(Ask) /\ WF_vars(PassOn) /\ WF_vars(Settle)

Spec == Init /\ [][Next]_vars /\ Fairness

(* -------------------------------- claims --------------------------------- *)

TypeOK ==
    /\ edge \in Servers \cup {None} /\ stage \in Stages /\ table \in [Servers -> Stages]
    /\ old \in {"calls", "cut", "back", "dead"} /\ names \in {Old, New} /\ seen \subseteq {Old, New}
    /\ pass \in {"idle", "read", "published", "refused"} /\ knew \in Stages
    /\ {day, named, takes, moved, cert, ordering, willing} \subseteq BOOLEAN
    /\ {asked, from} \subseteq Servers \cup {None} /\ sent \in [Servers -> 0..2]

\* While Old's agent has never gone quiet and the 24 hours are not over, a visitor's TLS ends where there is a
\* certificate for the app.
EndsWhereCertified ==
    old = "calls" /\ ~day => \A door \in Doors : EndsAt(door) = Old \/ (EndsAt(door) = New /\ cert)

\* New's router takes what Old's sends on over the channel: New's table lists Old's key.
ListsOld ==
    \/ table[New] \in {"switched", "led"} \/ edge = Old
    \/ table[New] = "booked" /\ (Mode # "unlisted" \/ edge = New)

\* A server knows the app while its table has it: Old until the move is over, though from the switch on only to send
\* its visitors on to a New that takes them, and New from the booking on.
Knows(s) == CASE s = Old -> table[Old] \in {"none", "booked"}
                              \/ (table[Old] \in {"switched", "led"} /\ ListsOld)
              [] s = New -> table[New] # "none"
              [] OTHER -> FALSE

\* No visitor is refused because no server on the way knows the app any more. (One sent to a dead server is lost.)
NoneRefused == \A door \in Doors : (EndsAt(door) = Old /\ old = "dead") \/ Knows(EndsAt(door))

\* No server is passed the same challenge by another twice.
NeverPassedTwice == \A s \in Servers : sent[s] < 2

\* If a move that is not over sees its 24 hours pass, it ends, whatever the authority does, and once the DNS provider
\* takes the change.
MoveEnds == WF_vars(DayOver) => (stage = "booked" ~> stage = "done")

\* An authority that answers in the end has given New its certificate, though the 24 hours never pass. (Unless the edge
\* address is at an Old that no longer calls: another server takes it then.)
CertificateComes == willing /\ stage = "switched" ~> cert \/ (edge = Old /\ old # "calls")

\* Nobody goes on being led to an Old that died, though the 24 hours never pass.
DeadLeadsNobody == [](~day) => (old = "dead" /\ edge # Old ~> \A door \in Doors : EndsAt(door) # Old)

=============================================================================
