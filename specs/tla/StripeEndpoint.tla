--------------------------- MODULE StripeEndpoint ---------------------------
(***************************************************************************)
(* The events Weft's webhook endpoint at Stripe sends (decision 0261).     *)
(*                                                                         *)
(* Stripe takes the endpoint's whole list of events: no call adds one, and *)
(* none writes only if the list is still as it was read. So a control      *)
(* plane that finds an event missing reads the list and writes it back     *)
(* longer. `Needs` is what each one's release needs: two releases overlap  *)
(* in a deploy. Each may stop between its read and its write, or have the  *)
(* write refused. Meanwhile a person adds and removes events in Stripe's   *)
(* Dashboard, a few times at most.                                         *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Planes,
    Needs,      \* [Planes -> SUBSET Events]
    Extra,      \* events a person may add that no Weft needs
    MaxEdits,
    KeepsWhatItRead,    \* FALSE: it writes only what it needs
    ChecksAgain         \* FALSE: each control plane checks once, as it starts

Unread == {"unread"}
Events == Extra \cup UNION {Needs[p] : p \in Planes}

VARIABLES
    sent,       \* the endpoint's events at Stripe
    read,       \* what each control plane read and has not yet acted on
    checked,    \* the control planes that finished a check
    edits,
    added,      \* for each control plane, what others added since it read
    lost,       \* events a control plane's write took away
    dropped     \* of those, the ones that were there when it read

vars == <<sent, read, checked, edits, added, lost, dropped>>

TypeOK ==
    /\ sent \subseteq Events
    /\ \A p \in Planes : read[p] = Unread \/ read[p] \subseteq Events
    /\ checked \subseteq Planes
    /\ edits \in 0..MaxEdits
    /\ \A p \in Planes : added[p] \subseteq Events
    /\ lost \subseteq Events
    /\ dropped \subseteq lost

Init ==
    /\ sent \in SUBSET Events
    /\ read = [p \in Planes |-> Unread]
    /\ checked = {}
    /\ edits = 0
    /\ added = [p \in Planes |-> {}]
    /\ lost = {}
    /\ dropped = {}

MayCheck(p) == read[p] = Unread /\ (ChecksAgain \/ p \notin checked)

\* A check that finds everything there writes nothing. A later one that does changes nothing here either.
FindsAll(p) ==
    /\ MayCheck(p)
    /\ p \notin checked
    /\ Needs[p] \subseteq sent
    /\ checked' = checked \cup {p}
    /\ UNCHANGED <<sent, read, edits, added, lost, dropped>>

Read(p) ==
    /\ MayCheck(p)
    /\ ~(Needs[p] \subseteq sent)
    /\ read' = [read EXCEPT ![p] = sent]
    /\ added' = [added EXCEPT ![p] = {}]
    /\ UNCHANGED <<sent, checked, edits, lost, dropped>>

Write(p) ==
    /\ read[p] # Unread
    /\ sent' = IF KeepsWhatItRead THEN read[p] \cup Needs[p] ELSE Needs[p]
    /\ lost' = lost \cup (sent \ sent')
    /\ dropped' = dropped \cup ((sent \ sent') \ added[p])
    /\ added' = [q \in Planes |-> added[q] \cup (sent' \ sent)]
    /\ read' = [read EXCEPT ![p] = Unread]
    /\ checked' = checked \cup {p}
    /\ UNCHANGED edits

\* It stops before it wrote, or Stripe refuses the write: what it read is forgotten, and it has not checked.
Stop(p) ==
    /\ read[p] # Unread
    /\ read' = [read EXCEPT ![p] = Unread]
    /\ UNCHANGED <<sent, checked, edits, added, lost, dropped>>

Edit(e) ==
    /\ edits < MaxEdits
    /\ edits' = edits + 1
    /\ \/ /\ e \notin sent
          /\ sent' = sent \cup {e}
          /\ added' = [q \in Planes |-> added[q] \cup {e}]
       \/ /\ e \in sent
          /\ sent' = sent \ {e}
          /\ UNCHANGED added
    /\ UNCHANGED <<read, checked, lost, dropped>>

\* Nothing in hand: a place to rest, not a deadlock.
Rest == (\A p \in Planes : read[p] = Unread) /\ UNCHANGED vars

Next ==
    \/ \E p \in Planes : FindsAll(p) \/ Read(p) \/ Write(p) \/ Stop(p)
    \/ \E e \in Events : Edit(e)
    \/ Rest

Spec ==
    /\ Init
    /\ [][Next]_vars
    \* Strong fairness for the write: a control plane that reads again and again is not stopped before every write.
    /\ \A p \in Planes : WF_vars(FindsAll(p)) /\ WF_vars(Read(p)) /\ SF_vars(Write(p))

-----------------------------------------------------------------------------
\* A write takes away only what somebody added between its read and itself.
OnlyWhatCrossed == dropped = {}

\* Too much to ask of Stripe's API: no event is ever taken away.
NoneTakenAway == lost = {}

\* Every event a running Weft needs is there in the end, and stays.
AllThereInTheEnd == <>[](\A p \in Planes : Needs[p] \subseteq sent)
=============================================================================
