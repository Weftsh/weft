---------------------------- MODULE ServerOffline ----------------------------
(***************************************************************************)
(* A server going offline and coming back, told to its team once each      *)
(* (decision 0074; ServerStore::went_offline and came_back,                *)
(* crates/application/src/offline.rs).                                     *)
(*                                                                         *)
(* The server's agent calls the control plane, or a minute passes without  *)
(* a call. Every control plane looks at the server every half minute, with *)
(* no lock between them: it reads what it can (the last call, and what the *)
(* team was last told) and, when the two disagree, asks the store to       *)
(* change what the team was told. The one whose change the store makes     *)
(* writes the entry in the activity log.                                   *)
(*                                                                         *)
(* Mode "correct": the store makes the change only if the team was last    *)
(* told the other thing and the server's last call, as the store holds it  *)
(* then, says the change is true. "stale": the store checks what the team  *)
(* was told, but takes the plane's word, read before, for the last call.   *)
(* "unlocked": a plane writes what it decided from its own read, checking  *)
(* nothing again.                                                          *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS
    Planes,
    Flips,      \* how many times the agent may start or stop calling: keeps the model finite
    Mode

VARIABLES
    calling,    \* the agent called within the last minute
    flips,      \* how many times calling has changed
    told,       \* what the team was last told, as the store holds it: "online" or "offline"
    log,        \* the activity log's entries for the server, oldest first
    wrong,      \* an entry was written that was not true when it was written
    seen,       \* seen[p]: what plane p read: [calling |-> ..., told |-> ...]
    pc          \* pc[p]: "idle", or "read" once it has read

vars == <<calling, flips, told, log, wrong, seen, pc>>

Word(c) == IF c THEN "online" ELSE "offline"

Init ==
    /\ calling = TRUE
    /\ flips = 0
    /\ told = "online"
    /\ log = <<>>
    /\ wrong = FALSE
    /\ seen = [p \in Planes |-> [calling |-> TRUE, told |-> "online"]]
    /\ pc = [p \in Planes |-> "idle"]

\* The agent calls again, or a minute passes without a call.
Flip ==
    /\ flips < Flips
    /\ calling' = ~calling
    /\ flips' = flips + 1
    /\ UNCHANGED <<told, log, wrong, seen, pc>>

Read(p) ==
    /\ pc[p] = "idle"
    /\ seen' = [seen EXCEPT ![p] = [calling |-> calling, told |-> told]]
    /\ pc' = [pc EXCEPT ![p] = "read"]
    /\ UNCHANGED <<calling, flips, told, log, wrong>>

\* What the plane asks for: the word for what it read of the last call, if the team was told otherwise.
Wants(p) == Word(seen[p].calling)

\* Whether the store makes the change the plane asks for.
Makes(p) ==
    CASE Mode = "correct" -> told /= Wants(p) /\ Word(calling) = Wants(p)
      [] Mode = "stale" -> told /= Wants(p)
      [] Mode = "unlocked" -> TRUE

Tell(p) ==
    /\ pc[p] = "read"
    /\ seen[p].told /= Wants(p)
    /\ IF Makes(p)
          THEN /\ told' = Wants(p)
               /\ log' = Append(log, Wants(p))
               /\ wrong' = (wrong \/ Word(calling) /= Wants(p))
          ELSE UNCHANGED <<told, log, wrong>>
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<calling, flips, seen>>

\* What the plane read agrees with what the team was told: nothing to do this time.
Pass(p) ==
    /\ pc[p] = "read"
    /\ seen[p].told = Wants(p)
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ UNCHANGED <<calling, flips, told, log, wrong, seen>>

Next ==
    \/ Flip
    \/ \E p \in Planes : Read(p) \/ Tell(p) \/ Pass(p)

Spec == Init /\ [][Next]_vars /\ \A p \in Planes : WF_vars(Read(p)) /\ WF_vars(Tell(p)) /\ WF_vars(Pass(p))

-----------------------------------------------------------------------------
TypeOK ==
    /\ calling \in BOOLEAN
    /\ flips \in 0..Flips
    /\ told \in {"online", "offline"}
    /\ log \in Seq({"online", "offline"})
    /\ wrong \in BOOLEAN
    /\ pc \in [Planes -> {"idle", "read"}]

\* The team is told once each time: offline, then back online, then offline, never the same twice in a row.
OnceEach ==
    /\ Len(log) > 0 => log[1] = "offline"
    /\ \A i \in 1..(Len(log) - 1) : log[i] /= log[i + 1]

\* No entry says a server is offline while its agent is calling, or back while it is not.
NeverWrong == ~wrong

\* Once the agent keeps calling, or keeps quiet, the team is told so in the end.
ToldInTheEnd == <>[](told = Word(calling))
=============================================================================
