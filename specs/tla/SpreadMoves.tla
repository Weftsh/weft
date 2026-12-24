---------------------------- MODULE SpreadMoves ----------------------------
(***************************************************************************)
(* Whom each router believes about a visitor while the home of a spread    *)
(* production moves (decisions 0071 and 0178). A and B are the servers it  *)
(* moves between, there and back; C runs a spread of it; Far is a server   *)
(* it left long ago, which forwards a custom domain on to its home.        *)
(*                                                                         *)
(* A router sends a visitor on by the table it read last, and the router   *)
(* there takes the visitor by its own, read at another moment. It takes    *)
(* the channel only from the keys its table lists. Where that lists the    *)
(* sender's for the calls of a private network alone, the channel opens,   *)
(* and the visitor is taken for a call and answered 404.                   *)
(* So a server names whoever may send to it before they learn that they    *)
(* may, and until they have learned that they no longer do.                *)
(*                                                                         *)
(* A table is built in two reads: where the app is placed, then its moves. *)
(* A step may land between them.                                           *)
(*                                                                         *)
(* Mode "correct" is that. "switch": the new home and the spread learn     *)
(* each other at the switch. "forgets": the old home forgets the spread at *)
(* the switch. "far": the new home learns who forwards to it at the        *)
(* switch, and "farforgets": the old one forgets them there. "early": the  *)
(* new home is named as running the app from the booking on.               *)
(*                                                                         *)
(* Any server named as running the app may be sent to, whenever a router   *)
(* likes: which replicas are up, what each agent last said, and whether    *)
(* the spread starts, serves or leaves, only make that rarer. The switch   *)
(* waits for every visitor the old home has matched. A router is never two *)
(* steps behind: from the booking to the switch a build is brought to the  *)
(* new home, the forwarding window is ten minutes, and a failover waits a  *)
(* minute and a half. Each is long past a visitor on the way, too.         *)
(*                                                                         *)
(* Left out: the build and the start of the app (`Moves.tla`); how a       *)
(* spread comes and goes (`Spreads.tla`); where names and the edge lead    *)
(* (`MovedCertificates.tla`), so that a visitor may come to any server     *)
(* that has the app; a control plane out of a server's reach for longer    *)
(* than the window; and routers that have said no key.                     *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS A, B, C, Far, None, Mode

VARIABLES
    home,       \* where the app is placed
    stage,      \* the move: "none", "booked", "staged", "switched"
    from, to,   \* and its two ends
    dead,       \* the server that failed, or None
    building,   \* the table being built: whose, and the home it read first
    table,      \* what each router last read
    at,         \* the server a visitor is at or on the way to, or None
    by,         \* the server that sent it there, or None
    coming,     \* it is on its way there still
    hops,       \* how often it was sent on
    end         \* how the last one ended

placed == <<home, stage, from, to, dead>>
visitor == <<at, by, coming, hops, end>>
vars == <<home, stage, from, to, dead, building, table, at, by, coming, hops, end>>

Servers == {A, B, C, Far}
Now == [home |-> home, stage |-> stage, from |-> from, to |-> to]
Current(s) == s = dead \/ table[s] = Now

Init ==
    /\ home = A /\ stage = "none" /\ from = A /\ to = B
    /\ dead = None /\ building = [of |-> None, home |-> None] /\ table = [s \in Servers |-> Now]
    /\ at = None /\ by = None /\ coming = FALSE /\ hops = 0 /\ end = "none"

(* ----------------------------- a router's part --------------------------- *)

Moves(t) == t.stage # "none"
Switched(t) == t.stage = "switched"

\* What the router of `s` does with a visitor of the app, by its table.
Part(s) ==
    LET t == table[s] IN
    CASE Moves(t) /\ s = t.to -> IF Switched(t) THEN "serves" ELSE "holds"
      [] Moves(t) /\ s = t.from /\ t.stage = "staged" -> "holds"
      [] Moves(t) /\ s = t.from /\ Switched(t) -> "forwards"
      [] s \in {t.home, C} -> "serves"
      [] s = Far -> "forwards"
      [] OTHER -> "nothing"

ForwardsTo(s) == IF s # Far THEN table[s].to ELSE table[s].home

\* The servers of the app that the table of `s` names beside itself, and those of them it says run it. C is a spread
\* until a failover makes it the home.
Named(s) ==
    LET t == table[s]
        ofSpread == IF t.home = C THEN {} ELSE {C}
        newHome == IF Moves(t) /\ (Mode # "switch" \/ Switched(t)) THEN {t.to} ELSE {}
    IN  CASE s = C /\ t.home # C -> {t.home} \cup newHome
          [] Moves(t) /\ s = t.to -> IF Mode = "switch" /\ ~Switched(t) THEN {} ELSE ofSpread
          [] Moves(t) /\ s = t.from -> IF Mode = "forgets" /\ Switched(t) THEN {} ELSE ofSpread
          [] s = t.home -> ofSpread
          [] OTHER -> {}

Running(s) == {o \in Named(s) : o \in {table[s].home, C} \/ Mode = "early"}

\* The servers it says forward here.
Forwarding(s) ==
    LET t == table[s] IN
    (IF Moves(t) /\ s = t.to THEN {t.from} ELSE {}) \cup
    CASE s = Far -> {}
      [] Moves(t) /\ s = t.to -> IF Mode = "far" /\ ~Switched(t) THEN {} ELSE {Far}
      [] Moves(t) /\ s = t.from -> IF Mode = "farforgets" /\ Switched(t) THEN {} ELSE {Far}
      [] s \in {t.home, C} -> {Far}
      [] OTHER -> {}

Believes(s, o) == o \in Named(s) \cup Forwarding(s)

(* ------------------------------- the move -------------------------------- *)

Book ==
    /\ stage = "none" /\ dead = None /\ \A s \in Servers : ~Moves(table[s])
    /\ stage' = "booked" /\ from' = home /\ to' = (IF home = A THEN B ELSE A)
    /\ UNCHANGED <<home, dead, building, table, visitor>>

Stage ==
    /\ stage = "booked" /\ Current(to) /\ stage' = "staged"
    /\ UNCHANGED <<home, from, to, dead, building, table, visitor>>

Cancel ==
    /\ stage \in {"booked", "staged"} /\ stage' = "none"
    /\ UNCHANGED <<home, from, to, dead, building, table, visitor>>

\* The old home holds what comes, and has none left that it matched before.
Switch ==
    /\ stage = "staged" /\ Current(from) /\ ~(coming /\ by = from) /\ \A s \in Servers : Moves(table[s])
    /\ stage' = "switched" /\ home' = to
    /\ UNCHANGED <<from, to, dead, building, table, visitor>>

Settled == at = None /\ building.of = None /\ \A s \in Servers : Current(s)

End ==
    /\ stage = "switched" /\ Settled /\ stage' = "none"
    /\ UNCHANGED <<home, from, to, dead, building, table, visitor>>

\* The home fails, during the move or not, and the failover makes the spread the home.
Fail ==
    /\ stage \in {"none", "switched"} /\ dead = None /\ Settled
    /\ dead' = home /\ home' = C /\ stage' = "none"
    /\ UNCHANGED <<from, to, building, table, visitor>>

(* ------------------------------ the tables ------------------------------- *)

ReadsPlaces(s) ==
    /\ building.of = None /\ s # dead /\ ~Current(s)
    /\ building' = [of |-> s, home |-> home]
    /\ UNCHANGED <<placed, table, visitor>>

ReadsMoves(s) ==
    /\ building.of = s /\ building' = [of |-> None, home |-> None]
    /\ table' = [table EXCEPT ![s] = [Now EXCEPT !.home = building.home]]
    /\ UNCHANGED <<placed, visitor>>

(* ------------------------------ a visitor -------------------------------- *)

\* No name leads to a server the app is still to come to, nor, once the move is over, to the one it left.
Comes(s) ==
    /\ at = None /\ s # dead /\ s \in {home, C, Far} \cup (IF stage = "switched" THEN {from} ELSE {})
    /\ at' = s /\ by' = None /\ coming' = FALSE /\ hops' = 0 /\ end' = "none"
    /\ UNCHANGED <<placed, building, table>>

SentTo(o) ==
    /\ at' = o /\ by' = at /\ coming' = TRUE /\ hops' = hops + 1
    /\ UNCHANGED <<placed, building, table, end>>

SendsOn ==
    /\ at # None /\ ~coming /\ hops < 3
    /\ \/ Part(at) = "forwards" /\ SentTo(ForwardsTo(at))
       \/ Part(at) = "serves" /\ by = None /\ \E o \in Running(at) \ {at} : SentTo(o)

Ends(how) ==
    /\ at' = None /\ by' = None /\ coming' = FALSE /\ hops' = 0 /\ end' = how
    /\ UNCHANGED <<placed, building, table>>

Arrives ==
    /\ at # None /\ coming
    /\ CASE at = dead -> Ends("lost")
         [] at # dead /\ Believes(at, by) ->
                coming' = FALSE /\ UNCHANGED <<placed, building, table, at, by, hops, end>>
         [] OTHER -> Ends("refused") \/ Ends("call")

Answered ==
    /\ at # None /\ ~coming
    /\ CASE at = dead -> Ends("lost")
         [] at # dead /\ Part(at) = "serves" -> Ends("answered")
         [] at # dead /\ Part(at) = "nothing" -> Ends("nowhere")
         [] OTHER -> FALSE

Next ==
    \/ Book \/ Stage \/ Cancel \/ Switch \/ End \/ Fail
    \/ \E s \in Servers : ReadsPlaces(s) \/ ReadsMoves(s) \/ Comes(s)
    \/ SendsOn \/ Arrives \/ Answered

Fairness ==
    /\ WF_vars(Stage) /\ SF_vars(Switch)
    /\ \A s \in Servers : SF_vars(ReadsPlaces(s)) /\ WF_vars(ReadsMoves(s))
    /\ SF_vars(SendsOn \/ Answered) /\ WF_vars(Arrives)    \* one that is held looks again and again

Spec == Init /\ [][Next]_vars /\ Fairness

(* -------------------------------- claims --------------------------------- *)

TypeOK ==
    /\ home \in {A, B, C} /\ {from, to} = {A, B} /\ stage \in {"none", "booked", "staged", "switched"}
    /\ dead \in {A, B, None}
    /\ at \in Servers \cup {None} /\ by \in Servers \cup {None} /\ hops \in 0..3

\* No visitor is refused on the way, taken for a call, or left at a server that no longer has the app.
NoneRefused == end \notin {"refused", "call", "nowhere"}

\* Nobody sends one to a server the app is still to come to.
NoneTooEarly == by # None /\ at = to => stage \notin {"booked", "staged"}

\* None goes round: to the old home at the most, and from there to the new one.
SentOnTwiceAtMost == hops < 3

\* Every visitor is answered, or lost with a server that failed.
EveryVisitorEnds == at # None ~> at = None

=============================================================================
