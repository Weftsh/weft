------------------------------ MODULE SecretKey ------------------------------
(***************************************************************************)
(* Changing WEFT_SECRET_KEY while every app serves (decision 0176).        *)
(*                                                                         *)
(* Control planes share one database. The operator restarts each through   *)
(* three phases: "accept" (WEFT_SECRET_KEY_NEXT beside the old key: opens  *)
(* and checks under both, seals and signs under the old), "switched" (the  *)
(* new key with WEFT_SECRET_KEY_BEFORE: opens under both, seals under the  *)
(* new) and "new" (the new key alone). People write sealed values          *)
(* (variables, keys, tokens) through any plane; a switched plane's pass    *)
(* seals again what is under the old key, reading a value in one step and  *)
(* writing it back in a later one; and servers call any plane with their   *)
(* key, which a switched plane answers with one under the new key.         *)
(*                                                                         *)
(* Mode "correct": a plane is switched only once every plane accepts the   *)
(* new key; the pass writes back only over the bytes it read (a compare-   *)
(* and-set); and a plane ends the rotation only once the control plane     *)
(* says nothing is left under the old key. "eager": a plane is switched    *)
(* while another still holds the old key alone. "blind": the pass writes   *)
(* back whatever is there. "early": a plane drops the old key once every   *)
(* plane is switched, without asking what is left.                         *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Planes,
    Values,     \* the sealed values kept in the database
    Servers,    \* the servers calling in, each with its key
    MaxWrites,  \* how many times people write a value in a check
    Mode

VARIABLES
    phase,      \* phase[p]: "old", "accept", "switched" or "new"
    sealed,     \* sealed[v]: the key value v is sealed under
    content,    \* content[v]: which write of v the database holds
    latest,     \* latest[v]: the last write of v a person made
    writes,     \* how many writes people have made
    reading,    \* reading[p]: what plane p's pass read and has yet to write back, or None
    serverKey   \* serverKey[s]: the key server s's key is signed under

vars == <<phase, sealed, content, latest, writes, reading, serverKey>>

None == <<>>
Old == "old"
New == "new"

Init ==
    /\ phase = [p \in Planes |-> "old"]
    /\ sealed = [v \in Values |-> Old]
    /\ content = [v \in Values |-> 0]
    /\ latest = [v \in Values |-> 0]
    /\ writes = 0
    /\ reading = [p \in Planes |-> None]
    /\ serverKey = [s \in Servers |-> Old]

\* The keys plane p opens values and checks keys under.
Opens(p) ==
    CASE phase[p] = "old" -> {Old}
      [] phase[p] = "accept" -> {Old, New}
      [] phase[p] = "switched" -> {Old, New}
      [] phase[p] = "new" -> {New}

\* The key plane p seals values and signs keys under.
SealKey(p) == IF phase[p] \in {"switched", "new"} THEN New ELSE Old

AllSwitched == \A q \in Planes : phase[q] \in {"switched", "new"}

\* What the control plane says when asked: nothing left under the old key, and every plane switched.
NothingLeft ==
    /\ \A v \in Values : sealed[v] = New
    /\ \A s \in Servers : serverKey[s] = New
    /\ AllSwitched

\* The operator restarts plane p with the next key beside its own.
Begin(p) ==
    /\ phase[p] = "old"
    /\ phase' = [phase EXCEPT ![p] = "accept"]
    /\ UNCHANGED <<sealed, content, latest, writes, reading, serverKey>>

\* The operator restarts plane p with the new key, and the old one before it.
Switch(p) ==
    /\ phase[p] = "accept"
    /\ Mode = "eager" \/ \A q \in Planes : phase[q] # "old"
    /\ phase' = [phase EXCEPT ![p] = "switched"]
    /\ UNCHANGED <<sealed, content, latest, writes, reading, serverKey>>

\* A person writes value v through plane p.
Write(p, v) ==
    /\ writes < MaxWrites
    /\ writes' = writes + 1
    /\ sealed' = [sealed EXCEPT ![v] = SealKey(p)]
    /\ content' = [content EXCEPT ![v] = writes + 1]
    /\ latest' = [latest EXCEPT ![v] = writes + 1]
    /\ UNCHANGED <<phase, reading, serverKey>>

\* Plane p's pass reads value v, which is under the old key.
ReadForReseal(p, v) ==
    /\ reading[p] = None
    /\ SealKey(p) = New
    /\ sealed[v] = Old
    /\ Old \in Opens(p)
    /\ reading' = [reading EXCEPT ![p] = <<v, sealed[v], content[v]>>]
    /\ UNCHANGED <<phase, sealed, content, latest, writes, serverKey>>

\* Plane p's pass writes back what it read, sealed under the new key.
WriteReseal(p) ==
    /\ reading[p] # None
    /\ LET v == reading[p][1]
           k == reading[p][2]
           c == reading[p][3]
       IN IF Mode = "blind" \/ (sealed[v] = k /\ content[v] = c)
              THEN /\ sealed' = [sealed EXCEPT ![v] = New]
                   /\ content' = [content EXCEPT ![v] = c]
              ELSE UNCHANGED <<sealed, content>>
    /\ reading' = [reading EXCEPT ![p] = None]
    /\ UNCHANGED <<phase, latest, writes, serverKey>>

\* Server s calls plane p with a key under the old key; a switched plane lets it in and hands it one under the new.
Call(p, s) ==
    /\ serverKey[s] = Old
    /\ Old \in Opens(p)
    /\ SealKey(p) = New
    /\ serverKey' = [serverKey EXCEPT ![s] = New]
    /\ UNCHANGED <<phase, sealed, content, latest, writes, reading>>

\* The operator restarts plane p with the new key alone.
End(p) ==
    /\ phase[p] = "switched"
    /\ IF Mode = "early" THEN AllSwitched ELSE NothingLeft
    /\ phase' = [phase EXCEPT ![p] = "new"]
    /\ UNCHANGED <<sealed, content, latest, writes, reading, serverKey>>

Next ==
    \/ \E p \in Planes : Begin(p) \/ Switch(p) \/ End(p) \/ WriteReseal(p)
    \/ \E p \in Planes, v \in Values : Write(p, v) \/ ReadForReseal(p, v)
    \/ \E p \in Planes, s \in Servers : Call(p, s)

\* The passes and the servers' calls go on; what the operator does is theirs to choose.
Fairness ==
    /\ \A p \in Planes : WF_vars(WriteReseal(p)) /\ WF_vars(\E v \in Values : ReadForReseal(p, v))
    /\ \A p \in Planes, s \in Servers : WF_vars(Call(p, s))

Spec == Init /\ [][Next]_vars /\ Fairness

TypeOK ==
    /\ phase \in [Planes -> {"old", "accept", "switched", "new"}]
    /\ sealed \in [Values -> {Old, New}]
    /\ serverKey \in [Servers -> {Old, New}]
    /\ writes \in 0..MaxWrites

(* Every plane opens every value: none is sealed under a key some plane does not hold. *)
EveryValueOpens == \A p \in Planes, v \in Values : sealed[v] \in Opens(p)

(* Every plane lets every server in. *)
EveryServerLetIn == \A p \in Planes, s \in Servers : serverKey[s] \in Opens(p)

(* Sealing again never puts back what a person has since written over. *)
NoWriteLost == \A v \in Values : content[v] = latest[v]

(* Once every plane is switched, everything comes to be under the new key. *)
AllUnderTheNewKey == AllSwitched ~> NothingLeft
=============================================================================
