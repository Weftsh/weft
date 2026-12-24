----------------------------- MODULE GoneProject -----------------------------
(***************************************************************************)
(* What is written for a project as it is deleted (decision 0193;          *)
(* crates/adapters/postgres/src/project_deletion.rs, `delete_project` and  *)
(* `held`; pool.rs, moves_booking.rs and spreads.rs).                      *)
(*                                                                         *)
(* A deletion is one transaction: it locks the project's row, deletes the  *)
(* project's placements, then its moves, then its spreads, each statement  *)
(* seeing only what has committed by then, and records the project as      *)
(* deleted. Beside it, requests that read the project before it went write *)
(* for it whenever they like, after the deletion as well: a server's claim *)
(* places the app, a drain books its move, the autoscaler spreads it. Each *)
(* is a transaction of its own that holds the pool's one lock from its     *)
(* checks to its commit, and what it wrote is seen by nobody before that.  *)
(* A move and a spread are written only for an app that is placed. A move  *)
(* that switches changes the placement's row under the pool's lock, and so *)
(* waits for a deletion that has deleted the row, or has it wait.          *)
(*                                                                         *)
(* Mode "held": a writer first holds the project's row, shared with other  *)
(* writers and refused to a deletion, for the length of its transaction.   *)
(* Finding no row, having waited for a deletion if one held it, it then    *)
(* asks in a second statement whether the project was deleted, and writes  *)
(* nothing if so. "today": it asks nothing. "unheld": it asks whether the  *)
(* project was deleted, and holds nothing. "one-statement": it holds the   *)
(* row and asks in the same statement, which sees what had committed when  *)
(* it began, before it waited.                                             *)
(*                                                                         *)
(* A transaction may stop at any step, once each, and leaves nothing.      *)
(*                                                                         *)
(* Left out: which server, the room on it and the standing of each         *)
(* (Placement.tla, Moves.tla, Spreads.tla), and the pass that clears what  *)
(* was left behind every ten minutes, which hides this and does not stop   *)
(* it.                                                                     *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Claims,     \* requests that place the app
    Bookings,   \* requests that book a move of it
    Spreadings, \* requests that spread it
    Switches,   \* agents' reports that switch its move, changing the placement's row
    Tries,      \* how often each request is made
    Mode

VARIABLES
    gone,       \* the project's deletion has committed
    del,        \* how far the deletion is: "none", "asked", "locked", then the rows it deleted last, or "done"
    doomed,     \* rows the deletion has deleted, and not committed yet
    stopped,    \* the deletion has stopped part way once
    rows,       \* what is committed for the project, each row by the request that wrote it
    pc,         \* pc[w]: where request w is
    saw,        \* saw[w], in mode "one-statement": whether the project was deleted when w's statement began
    held,       \* the requests that hold the project's row
    pool,       \* the request that holds the pool's lock, or None
    tried       \* tried[w]: how often w was made

vars == <<gone, del, doomed, stopped, rows, pc, saw, held, pool, tried>>

None == "none"
Requests == Claims \cup Bookings \cup Spreadings \cup Switches
Placed == rows \cap Claims # {}

Init ==
    /\ gone = FALSE /\ del = "none" /\ doomed = {} /\ stopped = FALSE
    /\ rows = {}
    /\ pc = [w \in Requests |-> "idle"]
    /\ saw = [w \in Requests |-> FALSE]
    /\ held = {}
    /\ pool = None
    /\ tried = [w \in Requests |-> 0]

\* The deletion holds the project's row for itself.
Deleting == del \in {"locked", "placements", "moves", "spreads"}

-----------------------------------------------------------------------------
\* A request's transaction begins.
Begin(w) ==
    /\ pc[w] = "idle" /\ tried[w] < Tries /\ w \notin rows
    /\ pc' = [pc EXCEPT ![w] = IF w \in Switches THEN "held" ELSE "asks"]
    /\ saw' = [saw EXCEPT ![w] = Mode = "one-statement" /\ gone]
    /\ tried' = [tried EXCEPT ![w] = @ + 1]
    /\ UNCHANGED <<gone, del, doomed, stopped, rows, held, pool>>

\* It ends, having written nothing more, and lets go of what it held.
Ends(w) ==
    /\ pc' = [pc EXCEPT ![w] = "idle"]
    /\ held' = held \ {w}
    /\ pool' = IF pool = w THEN None ELSE pool

\* It asks for the project, and goes on unless it finds it deleted.
Ask(w) ==
    /\ pc[w] = "asks"
    /\ Mode \in {"held", "one-statement"} => ~Deleting
    /\ LET refused == CASE Mode = "today" -> FALSE
                        [] Mode = "one-statement" -> gone /\ saw[w]
                        [] OTHER -> gone
           holds == Mode \in {"held", "one-statement"} /\ ~gone
       IN IF refused THEN Ends(w)
          ELSE /\ pc' = [pc EXCEPT ![w] = "held"]
               /\ held' = IF holds THEN held \cup {w} ELSE held
               /\ UNCHANGED pool
    /\ UNCHANGED <<gone, del, doomed, stopped, rows, saw, tried>>

TakePool(w) ==
    /\ pc[w] = "held" /\ pool = None
    /\ pool' = w
    /\ pc' = [pc EXCEPT ![w] = "judges"]
    /\ UNCHANGED <<gone, del, doomed, stopped, rows, saw, held, tried>>

\* It judges what it reads under the pool's lock, and writes or ends: a claim where the app has no placement, a booking
\* or a spread where it has one. A switch changes the placement's row, once a deletion that deleted it is over.
Write(w) ==
    /\ pc[w] = "judges"
    /\ w \in Switches => doomed \cap Claims = {}
    /\ IF Placed = (w \notin Claims)
       THEN /\ pc' = [pc EXCEPT ![w] = "wrote"]
            /\ UNCHANGED <<held, pool>>
       ELSE Ends(w)
    /\ UNCHANGED <<gone, del, doomed, stopped, rows, saw, tried>>

Commit(w) ==
    /\ pc[w] = "wrote"
    /\ rows' = IF w \in Switches THEN rows ELSE rows \cup {w}
    /\ Ends(w)
    /\ UNCHANGED <<gone, del, doomed, stopped, saw, tried>>

\* Its control plane or its connection stops, and the database undoes it: on its first try only, so a request made
\* again is answered.
Stop(w) ==
    /\ pc[w] # "idle" /\ tried[w] < Tries
    /\ Ends(w)
    /\ UNCHANGED <<gone, del, doomed, stopped, rows, saw, tried>>

-----------------------------------------------------------------------------
AskDeletion ==
    /\ del = "none"
    /\ del' = "asked"
    /\ UNCHANGED <<gone, doomed, stopped, rows, pc, saw, held, pool, tried>>

\* It takes the project's row, once nobody holds it.
LockProject ==
    /\ del = "asked" /\ held = {}
    /\ del' = "locked"
    /\ UNCHANGED <<gone, doomed, stopped, rows, pc, saw, held, pool, tried>>

\* One statement deletes what is committed of one kind; a placement's row waits for a switch that changed it.
Delete(from, to, kind) ==
    /\ del = from
    /\ kind = Claims => \A w \in Switches : pc[w] # "wrote"
    /\ doomed' = doomed \cup (rows \cap kind)
    /\ del' = to
    /\ UNCHANGED <<gone, stopped, rows, pc, saw, held, pool, tried>>

DeleteRows ==
    \/ Delete("locked", "placements", Claims)
    \/ Delete("placements", "moves", Bookings)
    \/ Delete("moves", "spreads", Spreadings)

CommitDeletion ==
    /\ del = "spreads"
    /\ gone' = TRUE
    /\ del' = "done"
    /\ rows' = rows \ doomed
    /\ doomed' = {}
    /\ UNCHANGED <<stopped, pc, saw, held, pool, tried>>

StopDeletion ==
    /\ Deleting /\ ~stopped
    /\ stopped' = TRUE
    /\ del' = "none"
    /\ doomed' = {}
    /\ UNCHANGED <<gone, rows, pc, saw, held, pool, tried>>

\* Every request is over, and the deletion, if one was asked for: a place to rest.
Done ==
    /\ \A w \in Requests : pc[w] = "idle" /\ (tried[w] = Tries \/ w \in rows)
    /\ del \in {"none", "done"}
    /\ UNCHANGED vars

Works(w) == Ask(w) \/ TakePool(w) \/ Write(w) \/ Commit(w)
Deletes == LockProject \/ DeleteRows \/ CommitDeletion

Next ==
    \/ \E w \in Requests : Begin(w) \/ Works(w) \/ Stop(w)
    \/ AskDeletion \/ Deletes \/ StopDeletion
    \/ Done

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A w \in Requests : WF_vars(Begin(w)) /\ WF_vars(Works(w))
    /\ WF_vars(Deletes)

-----------------------------------------------------------------------------
TypeOK ==
    /\ gone \in BOOLEAN /\ stopped \in BOOLEAN
    /\ del \in {"none", "asked", "locked", "placements", "moves", "spreads", "done"}
    /\ rows \subseteq Requests \ Switches
    /\ doomed \subseteq rows
    /\ pc \in [Requests -> {"idle", "asks", "held", "judges", "wrote"}]
    /\ saw \in [Requests -> BOOLEAN]
    /\ held \subseteq Requests
    /\ pool \in Requests \cup {None}
    /\ tried \in [Requests -> 0..Tries]

\* No placement, no move and no spread is there for a project that is gone, at any moment after.
NothingOfTheGone == gone => rows = {}

\* An app has one placement, as before.
OnePlacement == \A v, w \in rows \cap Claims : v = w

\* A project that is not deleted is placed: nothing is refused but what is gone.
PlacedUnlessGone == <>(Placed \/ gone)

\* A deletion somebody asked for ends, whoever holds what.
DeletionEnds == (del = "asked") ~> (del \in {"none", "done"})

\* No request waits for good.
RequestsEnd == \A w \in Requests : (pc[w] # "idle") ~> (pc[w] = "idle")
=============================================================================
