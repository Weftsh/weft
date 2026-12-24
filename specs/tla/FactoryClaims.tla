---------------------------- MODULE FactoryClaims ----------------------------
(***************************************************************************)
(* One issue or pull request that several of the factory's agents claim    *)
(* and move at once (tools/factory/claim.py). All of them act on GitHub    *)
(* as one account, and each call to GitHub is a step of its own.           *)
(*                                                                         *)
(* A claim is that account's "eyes" reaction. An asker reads the item,     *)
(* then the reaction, then whether the claim has run out: it is an hour    *)
(* old, or the label was put on again since. It removes one that has, by   *)
(* its id, and puts on its own. GitHub answers "created" to one of those   *)
(* who ask at once and "there already" to the others. Then it reads the    *)
(* item again: the label may have come off since it looked, or was put on  *)
(* again, and then its claim has run out already. Either: it gives it      *)
(* back. So it does when GitHub does not answer that look, and stops with  *)
(* an error. Any asker may be gone after any step.                         *)
(*                                                                         *)
(* Left out here: an asker also gives its claim back when a mover holds    *)
(* the lock. That only makes fewer of them "mine", for the ten minutes a   *)
(* lock lasts at most. What it is for is FactoryRestarts.tla.              *)
(*                                                                         *)
(* A mistaken asker was told another account than the one GitHub knows it  *)
(* as. It sees no claim, its own included, so none it held would run out.  *)
(* GitHub's answer to its reaction names the account: it gives back what   *)
(* it made, and stops with an error.                                       *)
(*                                                                         *)
(* A mover reads the item and puts on the account's "rocket" reaction,     *)
(* which is the move's lock: GitHub answers "taken off" to several who     *)
(* take one label off at once, so that answer says nothing. It reads the   *)
(* item again, takes the old state label off, its lock too, and puts its   *)
(* new label on last. It may be gone after any step, and its lock stays:   *)
(* after ten minutes the next mover removes it, by its id.                 *)
(*                                                                         *)
(* One that gives the fixer a reason in words writes it as a comment in    *)
(* "holds": it has the lock, and saw the old label. So whoever says why is *)
(* who moves it. That it first looks whether there is something to fix     *)
(* only reads, before the lock, and is left out.                           *)
(*                                                                         *)
(* Mode "right" is the script. The naive versions: "deaf" takes any answer *)
(* to its reaction for a yes, "any" removes whatever claim or lock there   *)
(* is and not the one it read, "once" does not read the item again,        *)
(* "forever" lets no claim run out, "trusting" does not look whose         *)
(* reaction GitHub says it made, "answer" has no lock and goes by what     *)
(* GitHub says of the old label, "unread" does not read the item again     *)
(* once it has the lock, "again" ends a lock when the label is put on      *)
(* again, as a claim, and "first" adds the new label before the old is     *)
(* off.                                                                    *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Askers,
    Mistaken,   \* the askers that were told the wrong account
    Movers,     \* each moves the item from Old to a label of its own, named as it is
    MaxPuts,    \* how often the old label is put on
    Mode

VARIABLES
    labels,     \* the item's state labels
    puts,       \* how often Old was put on
    eyes,       \* the reaction there is: its id, or 0
    ids,        \* reactions made so far
    putOf,      \* putOf[id]: how often Old had been put on when that reaction was made
    hour,       \* the reactions that are an hour old
    asker,      \* where each asker is
    read,       \* the reaction each asker read, then the one it made
    mover,      \* where each mover is
    lock,       \* the mover whose lock is on the item, or "none"
    lockPut,    \* how often Old had been put on when each mover made its lock
    seen        \* the lock each mover read

moves == <<mover, lock, lockPut, seen>>
claims == <<eyes, ids, putOf, hour, asker, read>>
vars == <<labels, puts, claims, moves>>

Old == "old"
MaxIds == Cardinality(Askers) + MaxPuts * Cardinality(Askers)

Init ==
    /\ labels = {Old}
    /\ puts = 1
    /\ eyes = 0
    /\ ids = 0
    /\ putOf = [i \in 1..MaxIds |-> 0]
    /\ hour = {}
    /\ asker = [a \in Askers |-> "idle"]
    /\ read = [a \in Askers |-> 0]
    /\ mover = [m \in Movers |-> "idle"]
    /\ lock = "none"
    /\ lockPut = [m \in Movers |-> 0]
    /\ seen = [m \in Movers |-> "none"]

RanOut(id) == id \in hour \/ putOf[id] < puts

Goes(a, to) == asker' = [asker EXCEPT ![a] = to]
Reads(a, id) == read' = [read EXCEPT ![a] = id]

(* The item is in the state the asker was told of, or the answer is "gone". *)
LooksAtItem(a) ==
    /\ asker[a] = "idle"
    /\ Old \in labels
    /\ Goes(a, "item")
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, hour, read, moves>>

LooksAtClaim(a) ==
    /\ asker[a] = "item"
    /\ LET found == IF a \in Mistaken THEN 0 ELSE eyes
       IN Reads(a, found) /\ Goes(a, IF found = 0 THEN "free" ELSE "claimed")
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, hour, moves>>

(* "taken" sends the asker away: it may be started again later. *)
Judges(a) ==
    /\ asker[a] = "claimed"
    /\ IF RanOut(read[a]) /\ Mode # "forever"
       THEN Goes(a, "stale") /\ UNCHANGED read
       ELSE Goes(a, "idle") /\ Reads(a, 0)
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, hour, moves>>

RemovesStale(a) ==
    /\ asker[a] = "stale"
    /\ eyes' = IF eyes = read[a] \/ Mode = "any" THEN 0 ELSE eyes
    /\ Goes(a, "free")
    /\ Reads(a, 0)
    /\ UNCHANGED <<labels, puts, ids, putOf, hour, moves>>

Refused(a) == a \in Mistaken /\ Mode # "trusting"

Reacts(a) ==
    /\ asker[a] = "free"
    /\ IF eyes = 0
       THEN /\ ids' = ids + 1
            /\ eyes' = ids'
            /\ putOf' = [putOf EXCEPT ![ids'] = puts]
            /\ Reads(a, ids')
            /\ Goes(a, IF Refused(a) THEN "undo" ELSE IF Mode = "once" THEN "mine" ELSE "created")
       ELSE /\ IF Mode = "deaf" /\ ~Refused(a)
               THEN Goes(a, "created") /\ Reads(a, eyes)
               ELSE Goes(a, IF Refused(a) THEN "gone" ELSE "idle") /\ Reads(a, 0)
            /\ UNCHANGED <<ids, eyes, putOf>>
    /\ UNCHANGED <<labels, puts, hour, moves>>

LooksAgain(a) ==
    /\ asker[a] = "created"
    /\ Goes(a, IF Old \in labels /\ ~(putOf[read[a]] < puts) THEN "mine" ELSE "undo")
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, hour, read, moves>>

(* GitHub does not answer that look. *)
FailsToLook(a) ==
    /\ asker[a] = "created"
    /\ Goes(a, "error")
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, hour, read, moves>>

GivesBack(a) ==
    /\ asker[a] \in {"undo", "error"}
    /\ eyes' = IF eyes = read[a] THEN 0 ELSE eyes
    /\ Goes(a, IF Refused(a) \/ asker[a] = "error" THEN "gone" ELSE "idle")
    /\ Reads(a, 0)
    /\ UNCHANGED <<labels, puts, ids, putOf, hour, moves>>

(* Its session ends, or GitHub does not answer that it made or removed a reaction: one it made stays. *)
IsGone(a) ==
    /\ asker[a] # "gone"
    /\ Goes(a, "gone")
    /\ Reads(a, 0)
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, hour, moves>>

HourPasses ==
    /\ eyes \notin hour \cup {0}
    /\ hour' = hour \cup {eyes}
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, asker, read, moves>>

-----------------------------------------------------------------------------
Moves(m, to) == mover' = [mover EXCEPT ![m] = to]

MoverLooks(m) ==
    /\ mover[m] = "idle"
    /\ Old \in labels
    /\ Moves(m, IF Mode = "answer" THEN "holds" ELSE "looked")
    /\ UNCHANGED <<labels, puts, claims, lock, lockPut, seen>>

(* One that is gone may have been so for ten minutes. One at work has not: its calls with the lock end before that. *)
Locks(m) ==
    /\ mover[m] \in {"looked", "again"}
    /\ IF lock = "none"
       THEN /\ lock' = m
            /\ lockPut' = [lockPut EXCEPT ![m] = puts]
            /\ Moves(m, IF Mode = "unread" THEN "holds" ELSE "locked")
            /\ UNCHANGED seen
       ELSE /\ \/ Moves(m, "refused") /\ UNCHANGED seen
               \/ /\ mover[m] = "looked"
                  /\ mover[lock] = "failed" \/ (Mode = "again" /\ lockPut[lock] < puts)
                  /\ Moves(m, "stale")
                  /\ seen' = [seen EXCEPT ![m] = lock]
            /\ UNCHANGED <<lock, lockPut>>
    /\ UNCHANGED <<labels, puts, claims>>

RemovesLock(m) ==
    /\ mover[m] = "stale"
    /\ lock' = IF lock = seen[m] \/ Mode = "any" THEN "none" ELSE lock
    /\ Moves(m, "again")
    /\ UNCHANGED <<labels, puts, claims, lockPut, seen>>

MoverLooksAgain(m) ==
    /\ mover[m] = "locked"
    /\ Moves(m, IF Old \notin labels THEN "undo" ELSE IF Mode = "first" THEN "adds" ELSE "holds")
    /\ UNCHANGED <<labels, puts, claims, lock, lockPut, seen>>

(* GitHub may say "taken off" though another did it a moment before. *)
TakesOff(m) ==
    /\ mover[m] = "holds"
    /\ labels' = labels \ {Old}
    /\ \/ Moves(m, IF Mode = "first" THEN "moved" ELSE "off")
       \/ Old \notin labels /\ Moves(m, "undo")
    /\ UNCHANGED <<puts, claims, lock, lockPut, seen>>

(* Before the new label goes on, which starts the next agent: that one must not find the item locked. *)
Unlocks(m) ==
    /\ mover[m] \in {"off", "undo"}
    /\ lock' = IF lock = m THEN "none" ELSE lock
    /\ Moves(m, IF mover[m] = "off" THEN "adds" ELSE "refused")
    /\ UNCHANGED <<labels, puts, claims, lockPut, seen>>

PutsOn(m) ==
    /\ mover[m] = "adds"
    /\ labels' = labels \cup {m}
    /\ Moves(m, IF Mode = "first" THEN "holds" ELSE "moved")
    /\ UNCHANGED <<puts, claims, lock, lockPut, seen>>

(* It answers with the label still to be added, or its session ends. *)
Fails(m) ==
    /\ mover[m] \in {"locked", "holds", "off", "undo", "adds"}
    /\ Moves(m, "failed")
    /\ UNCHANGED <<labels, puts, claims, lock, lockPut, seen>>

(* Whoever has the item sends it back to the old state, also from no label at all after a move that failed. *)
IsPutBack ==
    /\ puts < MaxPuts
    /\ Old \notin labels
    /\ \A m \in Movers : mover[m] \notin {"off", "adds"}
    /\ labels' = {Old}
    /\ puts' = puts + 1
    /\ UNCHANGED <<claims, moves>>

Steps(a) ==
    \/ LooksAtItem(a) \/ LooksAtClaim(a) \/ Judges(a) \/ RemovesStale(a)
    \/ Reacts(a) \/ LooksAgain(a) \/ GivesBack(a)

Next ==
    \/ \E a \in Askers : Steps(a) \/ FailsToLook(a) \/ IsGone(a)
    \/ HourPasses
    \/ \E m \in Movers :
        \/ MoverLooks(m) \/ Locks(m) \/ RemovesLock(m) \/ MoverLooksAgain(m)
        \/ TakesOff(m) \/ Unlocks(m) \/ PutsOn(m) \/ Fails(m)
    \/ IsPutBack

(* An hour passes and agents are started. Nothing makes one go away, and nobody has to move the item. *)
Spec == Init /\ [][Next]_vars /\ WF_vars(HourPasses) /\ \A a \in Askers : WF_vars(Steps(a))

-----------------------------------------------------------------------------
TypeOK ==
    /\ labels \subseteq {Old} \cup Movers
    /\ puts \in 1..MaxPuts
    /\ ids \in 0..MaxIds /\ eyes \in 0..ids
    /\ hour \subseteq 1..MaxIds
    /\ asker \in [Askers -> {"idle", "item", "claimed", "stale", "free", "created", "undo", "error", "mine", "gone"}]
    /\ mover \in [Movers -> {"idle", "looked", "stale", "again", "locked", "holds", "off", "undo", "adds", "moved",
                             "refused", "failed"}]
    /\ lock \in Movers \cup {"none"}

(* Of all who were told "mine", at most one holds a claim that has not run out. *)
OneMine == Cardinality({a \in Askers : asker[a] = "mine" /\ ~RanOut(read[a])}) <= 1

(* Who was told the wrong account is never told "mine": it could not see that claim run out. *)
MistakenHasNone == \A a \in Mistaken : asker[a] # "mine"

(* Nobody is told "mine" of an item that had left the state by then. *)
MineInState == [][\A a \in Askers : (asker[a] # "mine" /\ asker'[a] = "mine") => Old \in labels]_vars

(* An item never has two state labels, so each time the old one is on, one mover at most adds its own. *)
OneState == Cardinality(labels) <= 1

(* A mover that writes its reason down has the item to move: no other one took it on. *)
ReasonIsActedOn == \A m \in Movers : mover[m] = "holds" => Old \in labels

(* A claimer that is gone does not hold the item: while it stays in the state and somebody asks who was told the right
   account, one has it again. *)
ClaimedAgain ==
    (Old \in labels /\ \A a \in Askers : asker[a] # "mine")
        ~> (Old \notin labels \/ (\E a \in Askers : asker[a] = "mine") \/ \A a \in Askers \ Mistaken : asker[a] = "gone")
=============================================================================
