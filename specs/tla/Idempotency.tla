---------------------------- MODULE Idempotency ----------------------------
(***************************************************************************)
(* Writes sent with an idempotency key (decision 0031;                     *)
(* bins/control-plane/src/idempotency.rs, the IdempotencyStore port).       *)
(*                                                                         *)
(* Several requests carry the same key from the same caller: an agent's    *)
(* retries, possibly at the same time, possibly with a different body by   *)
(* mistake. Each request takes the key, runs the write, and records its    *)
(* answer under the key. Taking the key is one atomic insert-if-absent:    *)
(* a request that finds the key in flight is told so at once; one that     *)
(* finds an answer gets that answer back if its body is the same, and is   *)
(* refused if not. A run that is refused (4xx), or fails before changing   *)
(* anything (5xx), gives the key back, so a retry runs: what it was        *)
(* refused for may have been put right. One that fails after it began *)
(* its write may have changed something (its answer could not be read back, *)
(* or the store's reply was lost): its key stays in flight. The control    *)
(* plane may crash while a request is in flight: its key then stays in     *)
(* flight until the record expires, and the request is cut off.            *)
(*                                                                         *)
(* Variant "naive" checks for the key, then takes it in a second step.     *)
(* Variant "expiring" gives a crashed request's key back after a while.    *)
(* Variant "forgiving" gives the key back after every failure, as the code *)
(* did until 21 December 2026: a rollback whose answer failed ran twice.   *)
(* Variant "keeping" keeps a refusal as an answer, as the code did until   *)
(* 22 December 2026: a deploy that waited for a card was refused all day.  *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Requests,   \* requests sent with the one key
    Bodies,     \* what each may carry
    Variant     \* "safe", "naive", "expiring", "forgiving" or "keeping"

VARIABLES
    entry,      \* what the store holds under the key: [state, body, run]
    phase,      \* phase[r]: where request r is
    body,       \* body[r]: what r carries
    got,        \* got[r]: what r was answered
    answerOf,   \* answerOf[r]: the request whose run r's answer is
    effects     \* the requests whose run changed something

vars == <<entry, phase, body, got, answerOf, effects>>

None == "none"
Empty == [state |-> "none", body |-> None, run |-> None]

TypeOK ==
    /\ entry.state \in {"none", "inflight", "done"}
    /\ phase \in [Requests -> {"new", "checked", "begun", "ran", "answered", "crashed"}]
    /\ got \in [Requests -> {"nothing", "fresh", "replay", "busy", "mismatch", "failed"}]
    /\ effects \subseteq Requests

Init ==
    /\ entry = Empty
    /\ phase = [r \in Requests |-> "new"]
    /\ body \in [Requests -> Bodies]
    /\ got = [r \in Requests |-> "nothing"]
    /\ answerOf = [r \in Requests |-> None]
    /\ effects = {}

Answer(r, what, run) ==
    /\ got' = [got EXCEPT ![r] = what]
    /\ answerOf' = [answerOf EXCEPT ![r] = run]
    /\ phase' = [phase EXCEPT ![r] = "answered"]

\* r finds the key already taken: in flight, or answered with the same body or another.
Found(r) ==
    /\ phase[r] = "new"
    /\ entry.state # "none"
    /\ IF entry.state = "inflight" THEN Answer(r, "busy", None)
       ELSE IF entry.body = body[r] THEN Answer(r, "replay", entry.run)
       ELSE Answer(r, "mismatch", None)
    /\ UNCHANGED <<entry, body, effects>>

\* r takes the free key in one atomic insert-if-absent.
Take(r) ==
    /\ Variant # "naive"
    /\ phase[r] = "new"
    /\ entry.state = "none"
    /\ entry' = [state |-> "inflight", body |-> body[r], run |-> r]
    /\ phase' = [phase EXCEPT ![r] = "begun"]
    /\ UNCHANGED <<body, got, answerOf, effects>>

\* Naive: r sees the key free ...
Check(r) ==
    /\ Variant = "naive"
    /\ phase[r] = "new"
    /\ entry.state = "none"
    /\ phase' = [phase EXCEPT ![r] = "checked"]
    /\ UNCHANGED <<entry, body, got, answerOf, effects>>

\* ... and takes it later, whatever happened in between.
Claim(r) ==
    /\ phase[r] = "checked"
    /\ entry' = [state |-> "inflight", body |-> body[r], run |-> r]
    /\ phase' = [phase EXCEPT ![r] = "begun"]
    /\ UNCHANGED <<body, got, answerOf, effects>>

\* r's write runs: it changes something, or is refused or fails before changing anything and gives the key back, or
\* changes something and fails all the same, and its key stays in flight.
Run(r) ==
    /\ phase[r] = "begun"
    /\ \/ /\ effects' = effects \cup {r}
          /\ phase' = [phase EXCEPT ![r] = "ran"]
          /\ UNCHANGED <<entry, got, answerOf>>
       \/ /\ entry' = IF Variant = "keeping" THEN [state |-> "done", body |-> body[r], run |-> r] ELSE Empty
          /\ Answer(r, "failed", None)
          /\ UNCHANGED effects
       \/ /\ effects' = effects \cup {r}
          /\ entry' = IF Variant = "forgiving" THEN Empty ELSE entry
          /\ Answer(r, "failed", None)
    /\ UNCHANGED body

\* r records its answer under the key, and answers.
Finish(r) ==
    /\ phase[r] = "ran"
    /\ entry' = [state |-> "done", body |-> body[r], run |-> r]
    /\ Answer(r, "fresh", r)
    /\ UNCHANGED <<body, effects>>

\* The control plane crashes while r is in flight: r is cut off, its key stays in flight.
Crash(r) ==
    /\ phase[r] \in {"begun", "ran"}
    /\ phase' = [phase EXCEPT ![r] = "crashed"]
    /\ UNCHANGED <<entry, body, got, answerOf, effects>>

\* Expiring: a crashed request's key is given back.
Expire ==
    /\ Variant = "expiring"
    /\ entry.state = "inflight"
    /\ phase[entry.run] = "crashed"
    /\ entry' = Empty
    /\ UNCHANGED <<phase, body, got, answerOf, effects>>

Settled == \A r \in Requests : phase[r] \in {"answered", "crashed"}

Rest ==
    /\ Settled
    /\ UNCHANGED vars

Next ==
    \/ \E r \in Requests : Found(r) \/ Take(r) \/ Check(r) \/ Claim(r) \/ Run(r) \/ Finish(r) \/ Crash(r)
    \/ Expire
    \/ Rest

Spec == Init /\ [][Next]_vars /\ WF_vars(Next)

(***************************************************************************)
(* What must hold.                                                         *)
(***************************************************************************)

\* One key changes something at most once, however many requests carry it and however they interleave.
AtMostOnce == Cardinality(effects) <= 1

\* A fresh answer is a run that changed something.
FreshIsTheRun == \A r \in Requests : got[r] = "fresh" => r \in effects

\* A replay is the answer of the run that changed something, for the same body.
ReplayIsTheRun ==
    \A r \in Requests : got[r] = "replay" => answerOf[r] \in effects /\ body[answerOf[r]] = body[r]

\* A request with another body under a used key never runs.
MismatchNeverRuns == \A r \in Requests : got[r] = "mismatch" => r \notin effects

\* Every request is answered, unless a crash cut it off.
EveryRequestSettles == <>Settled
=============================================================================
