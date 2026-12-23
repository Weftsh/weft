-------------------------- MODULE CertificateOrders --------------------------
(***************************************************************************)
(* When a router asks its authority for the certificate of a name Weft     *)
(* publishes itself (decision 0210): as soon as a control plane says that  *)
(* it has published the name, whatever the server's own resolver still     *)
(* remembers, and never so often that the authority stops answering. Let's *)
(* Encrypt forgives a name five failed validations an hour.                *)
(*                                                                         *)
(* A names pass on any control plane reads what the provider lists, then   *)
(* where the app runs, and writes what differs, with no lock between       *)
(* planes (`Names.tla`). When it ends it brings the store's record of the  *)
(* name to what it found or wrote at the provider, also when it changed    *)
(* nothing there; a name the provider refused is not recorded. A pass may  *)
(* be cut off anywhere, its control plane started again or gone for good.  *)
(*                                                                         *)
(* The router's table carries the record: the word. A table read late is   *)
(* as a record written late, so the two are one here. A word that leads    *)
(* here is gone by at once, with no lookup: after a refusal, `First` after *)
(* the first in a row and `Later` after each one more. With no word, or    *)
(* one that leads to another server, the name is asked for once an `Hour`, *)
(* and a refusal of such an order counts as the first of a row. The        *)
(* provider's name servers may answer later than its API: an order made in *)
(* between is refused.                                                     *)
(*                                                                         *)
(* Time goes in steps of 10 minutes: an `Hour` is 6, `Later` is 2 (20      *)
(* minutes) and `First` is 1. `First` stands for 1 minute, the only wait   *)
(* that is not to scale: it is shorter than a later one, and that is all   *)
(* the count of an hour asks of it. The router looks at the name every 10  *)
(* seconds and an order takes less than two minutes, so time never moves   *)
(* on over an order that is due, and an order and its answer are one step. *)
(*                                                                         *)
(* Mode "correct" is that. "deaf": the router goes by its own lookup, and  *)
(* its resolver remembers "no such name" from before the name was made.    *)
(* "early": the word is recorded before the provider has the name.         *)
(* "unrecorded": only a pass that changed something at the provider        *)
(* records. 15 minutes after each later refusal is an `Hour` of 8 with     *)
(* `Later` still 2: four of them to the hour, in steps of 7.5 minutes.     *)
(*                                                                         *)
(* Left out: several servers that ask for one name, each of which counts   *)
(* its own orders; wildcard certificates; and renewals, which go by no     *)
(* word. Also a router started again, which forgets its refusals; and a    *)
(* name with no word that the router's lookup finds here, as where         *)
(* somebody keeps it at the provider by hand: it is asked for on the       *)
(* ladder of decision 0018, as before.                                     *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Planes,      \* control planes, each running the names loop
    MaxChanges,  \* deploys, moves and removals of the app
    MaxFaults,   \* how often something goes wrong
    Faults,      \* what may: "cut" (a pass is cut off) and "refused" (the provider will not take the name)
    Hour,
    First,       \* from the first refusal in a row to the next order
    Later,       \* from each one after it
    Mode

ASSUME 0 < First /\ First < Later /\ Later < Hour
ASSUME Faults \subseteq {"cut", "refused"}

VARIABLES
    wanted,     \* where the app runs, by the store: "here" (this router's server), "there" or "none"
    published,  \* where the provider's API has the name
    answered,   \* where the provider's name servers say it is, which is what the authority goes by
    record,     \* the store's record of where the name is published: the word the router's table carries
    pc,         \* pc[p]: "idle", "read" (has read what is published), "write", "record" or "gone"
    hand,       \* hand[p]: what p read as published, then what it will write, then what it will record
    row,        \* refusals in a row, up to 2: every one from the second on waits the same
    since,      \* time since the last refusal or, before any, since the name was first held, up to an hour
    refused,    \* how long ago each refused order of the last hour was (history)
    cert,       \* the router holds a certificate
    ever,       \* everywhere the name was ever published (history)
    changes,
    faults

passes == <<pc, hand>>
router == <<row, since, refused, cert>>
vars == <<wanted, published, answered, record, passes, router, ever, changes, faults>>

Places == {"here", "there", "none"}

Init ==
    /\ wanted \in {"here", "there"}
    /\ published = "none" /\ answered = "none" /\ record = "none"
    /\ pc = [p \in Planes |-> "idle"] /\ hand = [p \in Planes |-> "none"]
    /\ row = 0 /\ since = 0 /\ refused = {} /\ cert = FALSE
    /\ ever = {"none"}
    /\ changes = 0 /\ faults = 0

\* The app is deployed, moved or removed.
Change(place) ==
    /\ changes < MaxChanges /\ place # wanted
    /\ wanted' = place /\ changes' = changes + 1
    /\ UNCHANGED <<published, answered, record, passes, router, ever, faults>>

(* ------------------------------ planes ----------------------------------- *)

\* p goes on to `step` with `place` in hand.
Goes(p, step, place) == pc' = [pc EXCEPT ![p] = step] /\ hand' = [hand EXCEPT ![p] = place]

ReadPublished(p) ==
    /\ pc[p] = "idle"
    /\ Goes(p, "read", published)
    /\ UNCHANGED <<wanted, published, answered, record, router, ever, changes, faults>>

ReadWanted(p) ==
    /\ pc[p] = "read"
    /\ CASE Mode = "early" -> Goes(p, "record", wanted)
         [] wanted # hand[p] -> Goes(p, "write", wanted)
         [] Mode = "unrecorded" -> Goes(p, "idle", "none")
         [] OTHER -> Goes(p, "record", wanted)
    /\ UNCHANGED <<wanted, published, answered, record, router, ever, changes, faults>>

Write(p) ==
    /\ pc[p] = "write"
    /\ published' = hand[p] /\ ever' = ever \cup {hand[p]}
    /\ IF Mode = "early" THEN Goes(p, "idle", "none") ELSE Goes(p, "record", hand[p])
    /\ UNCHANGED <<wanted, answered, record, router, changes, faults>>

\* The provider will not take the name, as one its owner holds there: the pass goes on, and records that it is nowhere.
WriteRefused(p) ==
    /\ pc[p] = "write" /\ "refused" \in Faults /\ faults < MaxFaults
    /\ faults' = faults + 1
    /\ Goes(p, "record", "none")
    /\ UNCHANGED <<wanted, published, answered, record, router, ever, changes>>

Record(p) ==
    /\ pc[p] = "record"
    /\ record' = hand[p]
    /\ IF Mode = "early" THEN Goes(p, "write", hand[p]) ELSE Goes(p, "idle", "none")
    /\ UNCHANGED <<wanted, published, answered, router, ever, changes, faults>>

\* A pass cut off: the provider or the store cannot be reached, a write's answer is lost, or the process ends. It
\* begins again, or is gone for good while the other plane goes on.
Cut(p) ==
    /\ pc[p] \in {"read", "write", "record"} /\ "cut" \in Faults /\ faults < MaxFaults
    /\ faults' = faults + 1
    /\ \/ Goes(p, "idle", "none")
       \/ (\E other \in Planes \ {p}: pc[other] # "gone") /\ Goes(p, "gone", "none")
    /\ UNCHANGED <<wanted, published, answered, record, router, ever, changes>>

(* ----------------------------- the provider ------------------------------ *)

\* The provider's name servers come to say what its API was told.
Spreads ==
    /\ answered # published /\ answered' = published
    /\ UNCHANGED <<wanted, published, record, passes, router, ever, changes, faults>>

(* ------------------------------ the router ------------------------------- *)

\* Whether the router takes the name to lead here.
LeadsHere == record = "here" /\ Mode # "deaf"

Wait ==
    CASE ~LeadsHere -> Hour
      [] row = 0 -> 0
      [] row = 1 -> First
      [] OTHER -> Later

Due == ~cert /\ since >= Wait

\* The authority is asked, and answers by what the name servers say.
Ask ==
    /\ Due
    /\ cert' = (answered = "here")
    /\ row' = IF cert' THEN 0 ELSE IF LeadsHere /\ row > 0 THEN 2 ELSE 1
    /\ since' = 0
    /\ refused' = IF cert' THEN {} ELSE refused \cup {0}
    /\ UNCHANGED <<wanted, published, answered, record, passes, ever, changes, faults>>

Tick ==
    /\ ~cert /\ ~Due
    /\ since' = since + 1
    /\ refused' = {ago + 1 : ago \in {a \in refused : a < Hour}}
    /\ UNCHANGED <<wanted, published, answered, record, passes, row, cert, ever, changes, faults>>

Next ==
    \/ \E place \in Places: Change(place)
    \/ \E p \in Planes: ReadPublished(p) \/ ReadWanted(p) \/ Write(p) \/ WriteRefused(p) \/ Record(p) \/ Cut(p)
    \/ Spreads \/ Ask \/ Tick

Fairness ==
    /\ \A p \in Planes: WF_vars(ReadPublished(p) \/ ReadWanted(p) \/ Write(p) \/ Record(p))
    /\ WF_vars(Spreads) /\ WF_vars(Ask \/ Tick)

Spec == Init /\ [][Next]_vars /\ Fairness

(* ------------------------------ claims ----------------------------------- *)

TypeOK ==
    /\ {wanted, published, answered, record} \subseteq Places
    /\ pc \in [Planes -> {"idle", "read", "write", "record", "gone"}] /\ hand \in [Planes -> Places]
    /\ row \in 0..2 /\ since \in 0..Hour /\ refused \subseteq 0..Hour

\* No five orders of the name are refused in any 60 minutes, the hourly one made just before the word came included.
NeverFiveAnHour == Cardinality(refused) < 5

\* No word says what no control plane published at the provider.
OnlyWhatWasPublished == record \in ever

\* A router that has a word leading to it, and has not been refused, asks at its next look: time never moves on over it.
AsksAtOnce == [][since' > since => ~(record = "here" /\ row = 0)]_vars

\* Once the app stops moving, the store's record is what the provider has, and that is where the app runs.
RecordComesTrue == <>[](record = published /\ published = wanted)

\* The router of the server where the app comes to rest holds its certificate.
CertificateComes == <>[](wanted = "here") => <>[]cert

=============================================================================
