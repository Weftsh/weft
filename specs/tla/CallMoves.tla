----------------------------- MODULE CallMoves -----------------------------
(***************************************************************************)
(* A call in a private network (decision 0167) to an app that moves from   *)
(* server A to server B (decision 0071), made by an app that runs on       *)
(* either (`answer` in bins/router/src/calls.rs). Moves.tla has the same   *)
(* of a visitor, who may be sent on by a name or by A; a call is only ever *)
(* sent on by the router behind the app that made it, and crosses between  *)
(* servers once.                                                           *)
(*                                                                         *)
(* Each router looks at a table it read earlier, again and again while it  *)
(* holds the call. A table is built in two reads, where the app is placed  *)
(* and then its part in the move, and the switch may land between them: A  *)
(* is then told to forward an app that the same table places on A.         *)
(*                                                                         *)
(* Mode "correct": a call is held while A lets go of the app, goes to the  *)
(* server the table says A forwards to, is held on B once it crossed there *)
(* until the app has arrived, and goes from B to A while the app is only   *)
(* on its way to B. "refuses": each of those but the forwarding is a       *)
(* refusal, as it was until 25 December 2026. "home": a forwarded app's    *)
(* call goes to where the table places it. "holds": B holds its own call   *)
(* until the app arrives. "back": B sends a call that crossed to it on to  *)
(* where the app is placed. "uncounted": A's agent stops the app though    *)
(* its router has matched a call to it.                                    *)
(*                                                                         *)
(* Taken for given, as Moves.tla has it: B has read of the move before its *)
(* build is there, and A runs the app again after a cancelled move before  *)
(* the next one gets that far. The wait is longer than a switch takes: a   *)
(* call held past it is told to try again.                                 *)
(*                                                                         *)
(* Left out: a call that crosses to A once A has begun to let go of the    *)
(* app, which is refused (`late`), and with it a caller on a third server; *)
(* and a server that fails.                                                *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS A, B, None, Mode

ASSUME Mode \in {"correct", "refuses", "home", "holds", "back", "uncounted"}

VARIABLES
    phase,      \* the move, as the store has it
    up,         \* the servers a process of the app runs on
    table,      \* what each router last read: where the app is placed, and that server's part in the move
    placed,     \* the placement read for the table being built for each, or None
    by, at,     \* the server a call was made on, or None, and the one whose router has it
    crossed,    \* how often it has crossed
    matched,    \* that router has counted it as the app's here, and is about to send it there
    late,       \* A was letting go of the app at some moment since the call was made
    end         \* how the last call ended

call == <<by, at, crossed, matched, late, end>>
vars == <<phase, up, table, placed, by, at, crossed, matched, late, end>>

Servers == {A, B}
Begun == {"staged", "switched", "over"}
Home == IF phase \in {"switched", "over"} THEN B ELSE A

Part(s) ==
    CASE s = A /\ phase = "staged" -> "leaving"
      [] s = A /\ phase = "switched" -> "forwarding"
      [] s = B /\ phase \in {"booked", "staged"} -> "arriving"
      [] s = B /\ phase = "switched" -> "arrived"
      [] OTHER -> "none"

\* What the router on `s` finds of the app in its table: a server with no part in a move has it where it is placed.
Finds(s) ==
    CASE table[s].part # "none" -> table[s].part
      [] table[s].home = s -> "here"
      [] OTHER -> "gone"

Current(s) == placed[s] = None /\ table[s] = [home |-> Home, part |-> Part(s)]

Init ==
    /\ phase = "none" /\ up = {A} /\ placed = [s \in Servers |-> None]
    /\ table = [s \in Servers |-> [home |-> A, part |-> "none"]]
    /\ by = None /\ at = A /\ crossed = 0 /\ matched = FALSE /\ late = FALSE /\ end = "none"

(* ------------------------------ the move --------------------------------- *)

Moves(to) == phase' = to /\ UNCHANGED <<up, table, placed, by, at, crossed, matched, end>>

Book == phase = "none" /\ Moves("booked") /\ UNCHANGED late

Stage ==
    /\ phase = "booked" /\ table[B].part = "arriving" /\ Finds(A) = "here" /\ A \in up
    /\ Moves("staged") /\ late' = TRUE

Cancel == phase \in {"booked", "staged"} /\ Moves("none") /\ UNCHANGED late

Switch == phase = "staged" /\ table[A].part = "leaving" /\ A \notin up /\ Moves("switched") /\ UNCHANGED late

Over == phase = "switched" /\ B \in up /\ Current(A) /\ Current(B) /\ Moves("over") /\ UNCHANGED late

(* ----------------------------- the servers ------------------------------- *)

\* The two reads of a table, the placement first. An agent asks for one again and again, whatever has changed.
Reads(s) ==
    /\ \/ placed[s] = None /\ placed' = [placed EXCEPT ![s] = Home] /\ UNCHANGED table
       \/ /\ placed[s] # None /\ placed' = [placed EXCEPT ![s] = None]
          /\ table' = [table EXCEPT ![s] = [home |-> placed[s], part |-> Part(s)]]
    /\ UNCHANGED <<phase, up, call>>

\* A's agent stops the app once its router lets go of it and has nothing left to send it.
Stops ==
    /\ A \in up /\ table[A].part = "leaving"
    /\ Mode = "uncounted" \/ ~(by # None /\ at = A /\ matched)
    /\ up' = up \ {A} /\ UNCHANGED <<phase, table, placed, call>>

Starts(s) ==
    /\ s \notin up /\ Finds(s) \in {"here", "arrived"}
    /\ up' = up \cup {s} /\ UNCHANGED <<phase, table, placed, call>>

(* -------------------------------- a call --------------------------------- *)

Calls(s) ==
    /\ by = None /\ by' = s /\ at' = s /\ crossed' = 0 /\ matched' = FALSE /\ end' = "none"
    /\ late' = (phase \in Begun \/ Finds(A) # "here")
    /\ UNCHANGED <<phase, up, table, placed>>

Ended(how) == end' = how /\ by' = None /\ at' = A /\ crossed' = 0 /\ matched' = FALSE /\ late' = FALSE

CrossesTo(s) ==
    IF crossed > 0 /\ Mode # "back"
    THEN Ended("refused")
    ELSE at' = s /\ crossed' = crossed + 1 /\ UNCHANGED <<by, matched, late, end>>

\* One look at the table; no step while the call is held.
Looks ==
    /\ by # None /\ ~matched /\ crossed < 2
    /\ CASE Finds(at) \in {"here", "arrived"} -> matched' = TRUE /\ UNCHANGED <<by, at, crossed, late, end>>
         [] Finds(at) = "gone" -> CrossesTo(table[at].home)
         [] Finds(at) = "forwarding" -> CrossesTo(IF Mode \in {"home", "refuses"} THEN table[at].home ELSE B)
         [] Finds(at) = "leaving" -> (Mode = "refuses" \/ crossed > 0) /\ Ended("refused")
         [] OTHER ->
              CASE Mode = "refuses" -> Ended("refused")
                [] crossed > 0 /\ Mode # "back" -> FALSE
                [] crossed = 0 /\ Mode = "holds" -> FALSE
                [] OTHER -> CrossesTo(table[at].home)
    /\ UNCHANGED <<phase, up, table, placed>>

\* A matched call is sent to the app; one whose app is still starting there waits for it.
Sent ==
    /\ by # None /\ matched
    /\ \/ at \in up /\ Ended("answered")
       \/ at \notin up /\ Finds(at) \notin {"here", "arrived"} /\ Ended("lost")
    /\ UNCHANGED <<phase, up, table, placed>>

Next ==
    \/ Book \/ Stage \/ Cancel \/ Switch \/ Over \/ Stops \/ Looks \/ Sent
    \/ \E s \in Servers : Reads(s) \/ Starts(s) \/ Calls(s)

Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Switch) /\ WF_vars(Stops) /\ SF_vars(Looks) /\ WF_vars(Sent)
    /\ \A s \in Servers : WF_vars(Reads(s)) /\ WF_vars(Starts(s))

(* -------------------------------- claims --------------------------------- *)

TypeOK ==
    /\ phase \in {"none", "booked"} \cup Begun /\ up \subseteq Servers
    /\ \A s \in Servers : placed[s] \in Servers \cup {None} /\ table[s].home \in Servers
    /\ by \in Servers \cup {None} /\ at \in Servers /\ matched \in BOOLEAN /\ late \in BOOLEAN
    /\ end \in {"none", "answered", "refused", "lost"}

\* No call made on A is refused, nor one made on B that was over before A began to let go of the app.
NoneRefused == [][end' = "refused" /\ by # None => by = B /\ late]_vars

\* No call is sent to the app on a server that has stopped it.
NoneLost == end # "lost"

CrossesOnce == crossed <= 1

\* A call that is not refused is not held for ever.
EveryCallEnds == by # None ~> by = None
=============================================================================
