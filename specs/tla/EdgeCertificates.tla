-------------------------- MODULE EdgeCertificates --------------------------
(***************************************************************************)
(* When a router asks its authority again for the certificate of a name at *)
(* the team's edge address (decisions 0086 and 0210), refused while that   *)
(* address led to another server. The authority goes to the address, and   *)
(* so to the server the provider routes it to: one that works passes the   *)
(* challenge on to where the app runs, whichever server that is, and a     *)
(* dead one does not.                                                      *)
(*                                                                         *)
(* The router's table says where the provider was last read to have the    *)
(* address: the word. It names no server from when a move is asked for     *)
(* until the address is read again, as the provider says yes before it has *)
(* moved it, and may fail to (`EdgeAddress.tla`). A refusal remembers the  *)
(* word its order began under. Once the table names a server, and another  *)
(* than that, the name is asked for at the router's next look. Otherwise   *)
(* it waits `First` after the first refusal in a row and `Later` after     *)
(* each one more. And never while `Most` refused orders lie in the last    *)
(* `Hour`: Let's Encrypt forgives a name five an hour.                     *)
(*                                                                         *)
(* An order's beginning and its answer are two steps, and the address may  *)
(* move between them. The authority may have come at any moment of it.     *)
(*                                                                         *)
(* Time goes in steps of 10 minutes: an `Hour` is 6, `Later` is 2 (20      *)
(* minutes) and `First`, 1 minute, is less than a step: 0. So several      *)
(* orders may be refused in one step, and `refused` is a sequence, which   *)
(* counts each. One refused an hour ago is out of the hour. The router     *)
(* looks every 10 seconds and an order takes less than two minutes, so     *)
(* time never moves on over an order that is due or under way. It may move *)
(* on over a move, and over a word not yet read. Nothing here counts moves *)
(* or time, so the address may move for ever, as often as it likes.        *)
(*                                                                         *)
(* Mode "correct" is that. "waits": a new word changes nothing.            *)
(* "answered": a refusal remembers the word of when the answer came.       *)
(* "accepted": the word is given at the provider's yes to a move.          *)
(* "uncapped": nothing counts the hour.                                    *)
(*                                                                         *)
(* The table is as new as the word here. A router whose table is older may *)
(* miss that the address left a server and came back between two of its    *)
(* tables. An order refused meanwhile was asked under the word it still    *)
(* has: `AsksAtNewWord` holds of it, `AsksWhereItRests` does not, and it   *)
(* waits its refusals out, as does one cut off from the control plane.     *)
(*                                                                         *)
(* Left out: a router started again, and a host that left the table and    *)
(* came back, both of which forget their refusals; several servers that    *)
(* ask for one name, each of which counts its own; wildcards, which are    *)
(* proved by DNS and not through the address; and renewals, which go by no *)
(* word. Also a server that dies or recovers under the address: with no    *)
(* new word, the refusals are waited out.                                  *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS
    Working,    \* servers that pass a challenge on to where the app runs
    Dead,       \* servers that do not
    None,       \* no server
    Hour,
    First,      \* from the first refusal in a row to the next order
    Later,      \* from each one after it
    Most,       \* refused orders in an hour, after which none is made
    Mode

Servers == Working \cup Dead

ASSUME Working \cap Dead = {} /\ None \notin Servers
ASSUME First < Later /\ Later < Hour

VARIABLES
    at,         \* the server the provider routes the address to
    moving,     \* the server that a move the provider said yes to is on its way to, or None
    word,       \* the server the router's table says the address is at, or None
    ordering,   \* an order is under way
    reaches,    \* whether the authority got through, at each moment of the order under way
    asked,      \* the word when the last order began (history)
    rested,     \* where the address rested when the last order began, or None while it was being moved (history)
    under,      \* the word the router remembers of its last refusal
    row,        \* refusals in a row, up to 2: every one from the second on waits the same
    refused,    \* how long ago each refused order of the last hour was, the newest first
    cert        \* the router holds the certificate

address == <<at, moving>>
order == <<ordering, reaches, asked, rested>>
memory == <<under, row, refused, cert>>
vars == <<address, word, order, memory>>

\* Where the address is, and None while it is being moved.
Rests == IF moving = None THEN at ELSE None

Init ==
    /\ at \in Servers /\ moving = None /\ word \in {at, None}
    /\ ordering = FALSE /\ reaches = {} /\ asked = None /\ rested = None
    /\ under = None /\ row = 0 /\ refused = <<>> /\ cert = FALSE

(* ------------------------------ the address ------------------------------ *)

\* The provider says yes to a move. It takes no other until this one is over.
Accepts(server) ==
    /\ moving = None /\ server # at
    /\ moving' = server
    /\ word' = IF Mode = "accepted" THEN server ELSE None
    /\ UNCHANGED <<at, order, memory>>

\* The move ends: the address has moved, or the provider failed to move it.
Ends ==
    /\ moving # None
    /\ at' \in {at, moving} /\ moving' = None
    /\ reaches' = IF ordering THEN reaches \cup {at' \in Working} ELSE reaches
    /\ UNCHANGED <<word, ordering, asked, rested, memory>>

\* A pass reads at the provider where the address is, and the table says so.
Reads ==
    /\ moving = None /\ word # at /\ word' = at
    /\ UNCHANGED <<address, order, memory>>

(* ------------------------------ the router ------------------------------- *)

\* The table names a server, and another than the last refusal was asked under.
NewWord == word # None /\ word # under /\ Mode # "waits"

Waited ==
    CASE refused = <<>> -> TRUE
      [] row = 1 -> Head(refused) >= First
      [] OTHER -> Head(refused) >= Later

Due ==
    /\ ~cert /\ ~ordering
    /\ row = 0 \/ NewWord \/ Waited
    /\ Len(refused) < Most \/ Mode = "uncapped"

Begins ==
    /\ Due
    /\ ordering' = TRUE /\ reaches' = {at \in Working}
    /\ asked' = word /\ rested' = Rests
    /\ UNCHANGED <<address, word, memory>>

\* The authority answers by what it found at the address when it came.
Answers ==
    /\ ordering /\ ordering' = FALSE /\ reaches' = {}
    /\ cert' \in reaches
    /\ IF cert'
       THEN under' = None /\ row' = 0 /\ refused' = <<>>
       ELSE /\ under' = IF Mode = "answered" THEN word ELSE asked
            /\ row' = IF row = 0 THEN 1 ELSE 2
            /\ refused' = <<0>> \o refused
    /\ UNCHANGED <<address, word, asked, rested>>

\* The router looked and did not ask, and 10 minutes pass.
Tick ==
    /\ ~cert /\ ~ordering /\ ~Due
    /\ refused' = LET older == [n \in DOMAIN refused |-> refused[n] + 1]
                      InHour(age) == age < Hour
                  IN SelectSeq(older, InHour)
    /\ UNCHANGED <<address, word, order, under, row, cert>>

Next == (\E server \in Servers: Accepts(server)) \/ Ends \/ Reads \/ Begins \/ Answers \/ Tick

Fairness == WF_vars(Ends) /\ WF_vars(Reads) /\ WF_vars(Begins) /\ WF_vars(Answers) /\ WF_vars(Tick)

Spec == Init /\ [][Next]_vars /\ Fairness

(* ------------------------------ claims ----------------------------------- *)

TypeOK ==
    /\ at \in Servers /\ {moving, word, asked, rested, under} \subseteq Servers \cup {None}
    /\ ordering \in BOOLEAN /\ reaches \subseteq BOOLEAN /\ (ordering <=> reaches # {})
    /\ row \in 0..2 /\ cert \in BOOLEAN
    /\ \A n \in DOMAIN refused: refused[n] \in 0..(Hour - 1)

\* No five orders of the name are refused in any 60 minutes, however often the address moves.
NeverFiveAnHour == Len(refused) < 5

\* The last order was refused, fewer than four were in the last hour, and nothing keeps the router from asking.
MayAsk == row > 0 /\ Len(refused) < 4

\* A router whose table names another server than its last refused order began under asks at its next look: time never
\* moves on over it.
AsksAtNewWord == [][Tick => ~(MayAsk /\ word # None /\ word # asked)]_vars

\* So does one whose table names the server the address rests at, if it did not rest there when that order began.
AsksWhereItRests == [][Tick => ~(MayAsk /\ word # None /\ word = Rests /\ word # rested)]_vars

\* Once the address rests at a server that passes challenges on, the router holds the certificate.
CertificateComes == <>[](Rests \in Working) => <>[]cert

=============================================================================
