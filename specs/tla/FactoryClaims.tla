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
(* item again: the label may have come off since it looked. Any asker may  *)
(* be gone after any step.                                                 *)
(*                                                                         *)
(* A mover reads the item, takes the old state label off, and puts its     *)
(* new one on only when GitHub answers that it was this mover that took    *)
(* it off. It may be gone in between.                                      *)
(*                                                                         *)
(* Mode "right" is the script. The naive versions: "deaf" takes any answer *)
(* to its reaction for a yes, "any" removes whatever claim is there and    *)
(* not the one it read, "once" does not read the item again, "forever"     *)
(* lets no claim run out, "both" adds its label whatever GitHub said of    *)
(* the old one, and "first" adds the new label before the old is off.      *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Askers,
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
    mover       \* where each mover is

vars == <<labels, puts, eyes, ids, putOf, hour, asker, read, mover>>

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

RanOut(id) == id \in hour \/ putOf[id] < puts

Goes(a, to) == asker' = [asker EXCEPT ![a] = to]
Reads(a, id) == read' = [read EXCEPT ![a] = id]

(* The item is in the state the asker was told of, or the answer is "gone". *)
LooksAtItem(a) ==
    /\ asker[a] = "idle"
    /\ Old \in labels
    /\ Goes(a, "item")
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, hour, read, mover>>

LooksAtClaim(a) ==
    /\ asker[a] = "item"
    /\ Reads(a, eyes)
    /\ Goes(a, IF eyes = 0 THEN "free" ELSE "claimed")
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, hour, mover>>

(* "taken" sends the asker away: it may be started again later. *)
Judges(a) ==
    /\ asker[a] = "claimed"
    /\ IF RanOut(read[a]) /\ Mode # "forever"
       THEN Goes(a, "stale") /\ UNCHANGED read
       ELSE Goes(a, "idle") /\ Reads(a, 0)
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, hour, mover>>

RemovesStale(a) ==
    /\ asker[a] = "stale"
    /\ eyes' = IF eyes = read[a] \/ Mode = "any" THEN 0 ELSE eyes
    /\ Goes(a, "free")
    /\ Reads(a, 0)
    /\ UNCHANGED <<labels, puts, ids, putOf, hour, mover>>

Reacts(a) ==
    /\ asker[a] = "free"
    /\ IF eyes = 0
       THEN /\ ids' = ids + 1
            /\ eyes' = ids'
            /\ putOf' = [putOf EXCEPT ![ids'] = puts]
            /\ Reads(a, ids')
            /\ Goes(a, IF Mode = "once" THEN "mine" ELSE "created")
       ELSE /\ IF Mode = "deaf" THEN Goes(a, "created") /\ Reads(a, eyes) ELSE Goes(a, "idle") /\ Reads(a, 0)
            /\ UNCHANGED <<ids, eyes, putOf>>
    /\ UNCHANGED <<labels, puts, hour, mover>>

LooksAgain(a) ==
    /\ asker[a] = "created"
    /\ Goes(a, IF Old \in labels THEN "mine" ELSE "undo")
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, hour, read, mover>>

GivesBack(a) ==
    /\ asker[a] = "undo"
    /\ eyes' = IF eyes = read[a] THEN 0 ELSE eyes
    /\ Goes(a, "idle")
    /\ Reads(a, 0)
    /\ UNCHANGED <<labels, puts, ids, putOf, hour, mover>>

(* Its session ends, or GitHub does not answer it: the reaction it may have made stays. *)
IsGone(a) ==
    /\ asker[a] # "gone"
    /\ Goes(a, "gone")
    /\ Reads(a, 0)
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, hour, mover>>

HourPasses ==
    /\ eyes \notin hour \cup {0}
    /\ hour' = hour \cup {eyes}
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, asker, read, mover>>

-----------------------------------------------------------------------------
Moves(m, to) == mover' = [mover EXCEPT ![m] = to]

MoverLooks(m) ==
    /\ mover[m] = "idle"
    /\ Old \in labels
    /\ Moves(m, IF Mode = "first" THEN "adds" ELSE "looked")
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, hour, asker, read>>

(* GitHub answers "not found" to all but the one that took it off: they changed nothing, and add nothing. *)
TakesOff(m) ==
    /\ mover[m] = "looked"
    /\ labels' = labels \ {Old}
    /\ Moves(m, IF Mode = "first" THEN "moved" ELSE IF Old \in labels \/ Mode = "both" THEN "adds" ELSE "refused")
    /\ UNCHANGED <<puts, eyes, ids, putOf, hour, asker, read>>

PutsOn(m) ==
    /\ mover[m] = "adds"
    /\ labels' = labels \cup {m}
    /\ Moves(m, IF Mode = "first" THEN "looked" ELSE "moved")
    /\ UNCHANGED <<puts, eyes, ids, putOf, hour, asker, read>>

(* It answers with the label still to be added, or its session ends. *)
Fails(m) ==
    /\ mover[m] = "adds"
    /\ Moves(m, "failed")
    /\ UNCHANGED <<labels, puts, eyes, ids, putOf, hour, asker, read>>

(* Whoever has the item sends it back to the old state, also from no label at all after a move that failed. *)
IsPutBack ==
    /\ puts < MaxPuts
    /\ Old \notin labels
    /\ \A m \in Movers : mover[m] # "adds"
    /\ labels' = {Old}
    /\ puts' = puts + 1
    /\ UNCHANGED <<eyes, ids, putOf, hour, asker, read, mover>>

Steps(a) ==
    \/ LooksAtItem(a) \/ LooksAtClaim(a) \/ Judges(a) \/ RemovesStale(a)
    \/ Reacts(a) \/ LooksAgain(a) \/ GivesBack(a)

Next ==
    \/ \E a \in Askers : Steps(a) \/ IsGone(a)
    \/ HourPasses
    \/ \E m \in Movers : MoverLooks(m) \/ TakesOff(m) \/ PutsOn(m) \/ Fails(m)
    \/ IsPutBack

(* An hour passes and agents are started. Nothing makes one go away, and nobody has to move the item. *)
Spec == Init /\ [][Next]_vars /\ WF_vars(HourPasses) /\ \A a \in Askers : WF_vars(Steps(a))

-----------------------------------------------------------------------------
TypeOK ==
    /\ labels \subseteq {Old} \cup Movers
    /\ puts \in 1..MaxPuts
    /\ ids \in 0..MaxIds /\ eyes \in 0..ids
    /\ hour \subseteq 1..MaxIds
    /\ asker \in [Askers -> {"idle", "item", "claimed", "stale", "free", "created", "undo", "mine", "gone"}]
    /\ mover \in [Movers -> {"idle", "looked", "adds", "moved", "refused", "failed"}]

(* Of all who were told "mine", at most one holds a claim that has not run out. *)
OneMine == Cardinality({a \in Askers : asker[a] = "mine" /\ ~RanOut(read[a])}) <= 1

(* Nobody is told "mine" of an item that had left the state by then. *)
MineInState == [][\A a \in Askers : (asker[a] # "mine" /\ asker'[a] = "mine") => Old \in labels]_vars

(* An item never has two state labels, so each time the old one is on, one mover at most adds its own. *)
OneState == Cardinality(labels) <= 1

(* A claimer that is gone does not hold the item: while it stays in the state and somebody asks, one has it again. *)
ClaimedAgain ==
    (Old \in labels /\ \A a \in Askers : asker[a] # "mine")
        ~> (Old \notin labels \/ (\E a \in Askers : asker[a] = "mine") \/ \A a \in Askers : asker[a] = "gone")
=============================================================================
