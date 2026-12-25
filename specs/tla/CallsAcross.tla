---------------------------- MODULE CallsAcross ----------------------------
(***************************************************************************)
(* How a call in a private network (decision 0167) that crosses to another *)
(* server gets through a move, between servers A and B, of the app it      *)
(* calls (decision 0071). The caller runs on C, which has no part in the   *)
(* move, or on B. A call is made at the router of the caller's server,     *)
(* which sends it to the router of the server its table places the app on. *)
(*                                                                         *)
(* Mode "correct": the server the app leaves holds a call that crossed to  *)
(* it while it lets go of the app. Once it forwards the app it passes no   *)
(* call on: it answers that the app moved, and where to. The router that   *)
(* sent the call sends it again itself, once, and only to a server its own *)
(* table names for the app; or holds it, where that is its own server. The *)
(* new server holds a call until the app has arrived.                      *)
(*                                                                         *)
(* "today": a call that crossed is refused by a server that lets go of the *)
(* app, or forwards it, as it was before #1006. "passes": the old server   *)
(* passes it on to the new one. "again": a call whose answer was cut off   *)
(* is sent again, though the app has had it. "unnamed": the call goes      *)
(* where the answer says, whatever the sender's own table names. "early":  *)
(* the new server sends a call to the app before it has arrived. "keeps":  *)
(* the old server holds a call for as long as it forwards the app.         *)
(*                                                                         *)
(* A router acts on the table it read last. A table is built in two reads, *)
(* where the app is placed and then its move, and a step may land between. *)
(*                                                                         *)
(* Taken for given: an app does not switch within the wait of one call     *)
(* after another move of it switched or was over; the old server forwards  *)
(* the app (ten minutes and more) for longer than a call waits, and until  *)
(* every router has read of the switch; and it runs the app again after a  *)
(* cancelled move before the next one stages it. A caller's router may     *)
(* miss the booking altogether: its call is then refused, as its table     *)
(* does not name the new server ("behind").                                *)
(*                                                                         *)
(* Left out: a call no network lets in, which each router refuses at once; *)
(* whether the caller itself moves or spreads (SpreadCallers.tla); an app  *)
(* that spreads; and a server that fails (ServerFailover.tla).             *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS A, B, C, None, Mode

ASSUME Mode \in {"correct", "today", "passes", "again", "unnamed", "early", "keeps"}

VARIABLES
    home,       \* where the app is placed
    stage,      \* its move: "none", "booked", "staged", "switched", "started"
    to,         \* the server it moves to, from the other of A and B; None while it does not move
    up,         \* the servers a process of the app runs on
    table,      \* what each router last read
    placed,     \* the placement read for the table being built for each, or None
    unread,     \* the servers whose routers had not read of the move when it switched, nor since
    by, at,     \* the server a call was made on, or None, and the one whose router has it
    via,        \* the server whose router sent it there, or None
    step,       \* there it "looks" for the app, is "matched" to it, or has "reached" it
    told,       \* where an answer said the app moved to, or None
    sent,       \* how often it was sent to another server
    got,        \* how often the app got it
    stray,      \* it was sent to a server the sender's table does not name for the app
    old,        \* a move of the app has switched, or was over, since it was made
    end         \* how the last call ended

store == <<home, stage, to>>
call == <<by, at, via, step, told, sent, got, stray, old, end>>
vars == <<home, stage, to, up, table, placed, unread, by, at, via, step, told, sent, got, stray, old, end>>

Servers == {A, B, C}
Callers == {B, C}
Other(s) == IF s = A THEN B ELSE A
Now == [home |-> home, stage |-> stage, to |-> to]

\* A server's part in the move, by table `t`: `part_of` in crates/domain/src/moves.rs.
Part(s, t) ==
    CASE t.stage \in {"booked", "staged"} /\ s = t.to -> "arriving"
      [] t.stage = "staged" /\ s = Other(t.to) -> "leaving"
      [] t.stage = "switched" /\ s = t.to -> "arrived"
      [] t.stage \in {"switched", "started"} /\ s = Other(t.to) -> "forwarding"
      [] OTHER -> "none"

\* What the router on `s` finds of the app in its table.
Finds(s) ==
    CASE Part(s, table[s]) # "none" -> Part(s, table[s])
      [] table[s].home = s -> "here"
      [] OTHER -> "gone"

\* The servers the table of `s` names for the app: `server` and `also_on`.
Names(s) == {table[s].home} \cup (IF table[s].stage = "none" THEN {} ELSE {A, B})

Current(s) == placed[s] = None /\ table[s] = Now

Init ==
    /\ home = A /\ stage = "none" /\ to = None /\ up = {A}
    /\ table = [s \in Servers |-> Now] /\ placed = [s \in Servers |-> None] /\ unread = {}
    /\ by = None /\ at = A /\ via = None /\ step = "looks" /\ told = None
    /\ sent = 0 /\ got = 0 /\ stray = FALSE /\ old = FALSE /\ end = "none"

(* ------------------------------ the move --------------------------------- *)

Apart == UNCHANGED <<up, table, placed, by, at, via, step, told, sent, got, stray, end>>

Book ==
    /\ stage = "none" /\ stage' = "booked" /\ to' = Other(home)
    /\ UNCHANGED <<home, unread, old>> /\ Apart

\* The new server has read of the move, as the build was brought to it.
Stage ==
    /\ stage = "booked" /\ Finds(to) = "arriving" /\ Finds(home) = "here" /\ home \in up
    /\ stage' = "staged" /\ UNCHANGED <<home, to, unread, old>> /\ Apart

Cancel ==
    /\ stage \in {"booked", "staged"} /\ stage' = "none" /\ to' = None
    /\ UNCHANGED <<home, unread, old>> /\ Apart

Switch ==
    /\ stage = "staged" /\ Finds(home) = "leaving" /\ home \notin up /\ ~old
    /\ stage' = "switched" /\ home' = to /\ old' = (by # None)
    /\ unread' = {s \in Servers : table[s].stage = "none"}
    /\ UNCHANGED to /\ Apart

Started ==
    /\ stage = "switched" /\ to \in up /\ stage' = "started"
    /\ UNCHANGED <<home, to, unread, old>> /\ Apart

Over ==
    /\ stage = "started" /\ (by = None \/ at # Other(to)) /\ \A s \in Servers : Current(s)
    /\ stage' = "none" /\ to' = None /\ old' = (by # None) /\ UNCHANGED <<home, unread>> /\ Apart

(* ----------------------------- the servers ------------------------------- *)

\* The two reads of a table. An agent asks for one again and again; one that finds nothing new is left out, but not one
\* whose first read is from before a switch that lands between the two: only a switch changes what that read finds.
Reads(s) ==
    /\ \/ /\ placed[s] = None /\ (table[s] # Now \/ stage = "staged")
          /\ placed' = [placed EXCEPT ![s] = home] /\ UNCHANGED <<table, unread>>
       \/ /\ placed[s] # None /\ placed' = [placed EXCEPT ![s] = None] /\ unread' = unread \ {s}
          /\ table' = [table EXCEPT ![s] = [home |-> placed[s], stage |-> stage, to |-> to]]
    /\ UNCHANGED <<store, up, call>>

\* The agent stops the app once its router lets go of it and has no call left that is the app's.
Stops(s) ==
    /\ s \in up /\ Finds(s) = "leaving" /\ ~(by # None /\ at = s /\ step # "looks")
    /\ up' = up \ {s} /\ UNCHANGED <<store, table, placed, unread, call>>

Starts(s) ==
    /\ s \notin up /\ Finds(s) \in {"here", "arrived"}
    /\ up' = up \cup {s} /\ UNCHANGED <<store, table, placed, unread, call>>

(* -------------------------------- a call --------------------------------- *)

Calls(s) ==
    /\ by = None /\ by' = s /\ at' = s /\ end' = "none"
    /\ UNCHANGED <<store, up, table, placed, unread, via, step, told, sent, got, stray, old>>

Ended(how) ==
    /\ end' = how /\ by' = None /\ at' = A /\ via' = None /\ step' = "looks" /\ told' = None
    /\ sent' = 0 /\ got' = 0 /\ stray' = FALSE /\ old' = FALSE

\* The router of `s` sends the call to the one of `next`.
Send(s, next) ==
    /\ at' = next /\ via' = s /\ step' = "looks" /\ sent' = sent + 1 /\ stray' = (stray \/ next \notin Names(s))
    /\ UNCHANGED <<by, told, got, old, end>>

\* What the router that has the call does with it, by one look at its table: one the app called there, or one it was
\* told of, and one that crossed.
OwnLook ==
    CASE Finds(at) \in {"here", "arrived"} -> "match"
      [] Finds(at) = "leaving" \/ (Finds(at) = "arriving" /\ told = at) -> "hold"
      [] told = None -> "send"
      [] sent < 2 /\ (told \in Names(at) \/ Mode = "unnamed") -> "follow"
      [] OTHER -> "refuse"

CrossedLook ==
    CASE Finds(at) \in {"here", "arrived"} -> "match"
      [] Finds(at) = "arriving" -> IF Mode = "early" THEN "match" ELSE "hold"
      [] Finds(at) = "leaving" -> IF Mode = "today" THEN "refuse" ELSE "hold"
      [] Finds(at) = "forwarding" /\ Mode = "keeps" -> "hold"
      [] Finds(at) = "forwarding" /\ Mode = "passes" -> "pass"
      [] Finds(at) = "forwarding" /\ Mode # "today" /\ told = None -> "tell"
      [] OTHER -> "refuse"

Look == IF at = by THEN OwnLook ELSE CrossedLook

\* No step while the call is held: its router looks again.
Looks ==
    /\ by # None /\ step = "looks"
    /\ CASE Look = "match" -> step' = "matched" /\ UNCHANGED <<by, at, via, told, sent, got, stray, old, end>>
         [] Look = "send" -> Send(at, IF Finds(at) = "forwarding" THEN table[at].to ELSE table[at].home)
         [] Look = "follow" -> Send(at, told)
         [] Look = "pass" -> Send(at, table[at].to)
         [] Look = "tell" ->
              told' = table[at].to /\ at' = by /\ UNCHANGED <<by, via, step, sent, got, stray, old, end>>
         [] Look = "refuse" ->
              Ended(IF at = by /\ told \notin Names(at) /\ by \in unread THEN "behind" ELSE "refused")
         [] OTHER -> FALSE
    /\ UNCHANGED <<store, up, table, placed, unread>>

\* A matched call goes to the app; one whose app is still starting there waits for it.
Reaches ==
    /\ by # None /\ step = "matched"
    /\ \/ /\ at \in up /\ step' = "reached" /\ got' = got + 1
          /\ UNCHANGED <<by, at, via, told, sent, stray, old, end>>
       \/ at \notin up /\ Finds(at) \notin {"here", "arrived"} /\ Ended("lost")
    /\ UNCHANGED <<store, up, table, placed, unread>>

\* The app answers, or the answer is cut off on its way: nobody can tell then what the app did with the call.
Answers ==
    /\ by # None /\ step = "reached"
    /\ \/ Ended("answered")
       \/ (Mode # "again" \/ sent = 2) /\ Ended("cut")
       \/ Mode = "again" /\ sent < 2 /\ \E s \in Names(by) \ {by} : Send(by, s)
    /\ UNCHANGED <<store, up, table, placed, unread>>

\* A call that waits is given up only while the app is really on its way: the switch, or the start, took too long.
GivesUp ==
    /\ by # None /\ (stage = "staged" \/ home \notin up)
    /\ (step = "looks" /\ Look = "hold") \/ (step = "matched" /\ at \notin up)
    /\ Ended("late") /\ UNCHANGED <<store, up, table, placed, unread>>

\* A call goes on, by one of these; each takes it further, so it takes only so many.
Goes == Looks \/ Reaches \/ Answers \/ GivesUp

Next ==
    \/ Book \/ Stage \/ Cancel \/ Switch \/ Started \/ Over
    \/ \E s \in Servers : Reads(s) \/ Stops(s) \/ Starts(s)
    \/ \E s \in Callers : Calls(s)
    \/ Goes

\* Nothing is taken for given of the move or the app: either may stand still for ever.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ \A s \in Servers : WF_vars(Reads(s))
    /\ SF_vars(Goes)

(* -------------------------------- claims --------------------------------- *)

TypeOK ==
    /\ home \in {A, B} /\ stage \in {"none", "booked", "staged", "switched", "started"} /\ to \in {A, B, None}
    /\ up \subseteq {A, B} /\ unread \subseteq Servers
    /\ \A s \in Servers : placed[s] \in {A, B, None} /\ table[s].home \in {A, B} /\ table[s].to \in {A, B, None}
    /\ by \in Callers \cup {None} /\ at \in Servers /\ via \in Servers \cup {None}
    /\ step \in {"looks", "matched", "reached"} /\ told \in {A, B, None} /\ sent \in 0..2 /\ got \in 0..2
    /\ stray \in BOOLEAN /\ old \in BOOLEAN
    /\ end \in {"none", "answered", "cut", "late", "behind", "refused", "lost"}

\* No call is refused because of the move, but by a router that has not read of it at all.
NoneRefused == end # "refused"

\* The app is reached only on a server that runs it at that moment.
NoneLost == end # "lost"

\* The app gets each call at most once.
AtMostOnce == got <= 1

\* Every router that takes a call has it from the router of the server the caller runs on.
FromItsOwnRouter == via \in {None, by}

\* A router sends a call only to a server its own table names for the app.
OnlyWhereNamed == ~stray

\* Every call is answered or refused.
EveryCallEnds == by # None ~> by = None

=============================================================================
