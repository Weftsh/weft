------------------------------ MODULE DomainLooks ------------------------------
(***************************************************************************)
(* The last known verdict on a custom domain, and the looks at it on the   *)
(* side (decision 0098; bins/control-plane/src/domain_checks.rs).          *)
(*                                                                         *)
(* A call that shows a project reads where production is reached, then     *)
(* asks for the verdict on its domain. One made against that address is    *)
(* the answer, however old; one that is old, or none, starts a look, unless*)
(* one against that address is under way. A person who lists the domains   *)
(* or adds one starts a look of their own. A look reads DNS at one moment  *)
(* and is kept at a later one, so an older look may end after a newer one. *)
(* Meanwhile DNS changes, production moves, the domain is removed and added*)
(* again, a look dies, and a verdict nobody asked for in a day goes.       *)
(*                                                                         *)
(* Mode "correct" is the design. "unordered" keeps whichever look ends     *)
(* last; "remembers" keeps a look begun before the domain was removed;     *)
(* "leaks" still counts a look that died as under way; "anyaddress"        *)
(* answers with a verdict made against another address.                    *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS
    Changes,    \* how many times DNS, production or the project changes, or a look dies
    Most,       \* how many looks are under way at once, at most
    Mode

Addresses == {"a", "b"}
None == [against |-> "none", right |-> "none", before |-> FALSE]

VARIABLES
    dns,        \* where the domain points
    production, \* where production is reached
    added,      \* whether the domain is the project's
    looks,      \* the looks under way, in the order they began
    under,      \* the addresses a look on the side is counted as under way against
    kept,       \* the verdict kept
    old,        \* whether it is older than twenty seconds
    call,       \* the address a call read before it asks, or "none"
    changes,
    told,       \* whether a look begun since the last change was kept
    mixed       \* whether a call was answered with a verdict on another address

vars == <<dns, production, added, looks, under, kept, old, call, changes, told, mixed>>

\* `verified` is what it read, "unread" before; `passed`: a look begun after it was kept; `before`: the domain was
\* removed since it began; `since`: nothing changed since it began.
Look == [against: Addresses, side: BOOLEAN, verified: {"unread", "yes", "no"}, passed: BOOLEAN,
         before: BOOLEAN, since: BOOLEAN]
Began(address, side) == [against |-> address, side |-> side, verified |-> "unread", passed |-> FALSE,
                         before |-> FALSE, since |-> TRUE]

TypeOK ==
    /\ dns \in Addresses \cup {"none"}
    /\ production \in Addresses
    /\ added \in BOOLEAN
    /\ looks \in Seq(Look) /\ Len(looks) <= Most
    /\ under \subseteq Addresses
    /\ kept = None \/ kept \in [against: Addresses, right: {"yes", "no"}, before: BOOLEAN]
    /\ old \in BOOLEAN
    /\ call \in Addresses \cup {"none"}
    /\ changes \in 0..Changes
    /\ told \in BOOLEAN
    /\ mixed \in BOOLEAN

Init ==
    /\ dns = "a"
    /\ production = "a"
    /\ added = TRUE
    /\ looks = <<>>
    /\ under = {}
    /\ kept = None
    /\ old = FALSE
    /\ call = "none"
    /\ changes = 0
    /\ told = FALSE
    /\ mixed = FALSE

Without(at) == SubSeq(looks, 1, at - 1) \o SubSeq(looks, at + 1, Len(looks))
\* The looks on the side counted once `look` is over: its own no longer is, and one the domain's removal let go of
\* counts for nothing.
Over(look) == IF look.side /\ ~look.before THEN under \ {look.against} ELSE under

Changed ==
    /\ changes < Changes
    /\ changes' = changes + 1
    /\ told' = FALSE

Outdated(some, removed) ==
    [i \in 1..Len(some) |-> [some[i] EXCEPT !.since = FALSE, !.before = @ \/ removed]]

DnsChanges ==
    /\ Changed
    /\ \E to \in (Addresses \cup {"none"}) \ {dns} : dns' = to
    /\ looks' = Outdated(looks, FALSE)
    /\ UNCHANGED <<production, added, under, kept, old, call, mixed>>

ProductionMoves ==
    /\ Changed
    /\ \E to \in Addresses \ {production} : production' = to
    /\ looks' = Outdated(looks, FALSE)
    /\ UNCHANGED <<dns, added, under, kept, old, call, mixed>>

\* What is kept of the domain goes with it, and what is under way is let go of.
Removed ==
    /\ added
    /\ Changed
    /\ added' = FALSE
    /\ looks' = Outdated(looks, TRUE)
    /\ under' = {}
    /\ kept' = None
    /\ old' = FALSE
    /\ UNCHANGED <<dns, production, call, mixed>>

\* Adding it looks at it as a person waits.
Added ==
    /\ ~added
    /\ Len(looks) < Most
    /\ added' = TRUE
    /\ looks' = Append(looks, Began(production, FALSE))
    /\ UNCHANGED <<dns, production, under, kept, old, call, changes, told, mixed>>

\* A person lists the project's domains.
Listed ==
    /\ added
    /\ Len(looks) < Most
    /\ looks' = Append(looks, Began(production, FALSE))
    /\ UNCHANGED <<dns, production, added, under, kept, old, call, changes, told, mixed>>

CallReads ==
    /\ added
    /\ call = "none"
    /\ call' = production
    /\ UNCHANGED <<dns, production, added, looks, under, kept, old, changes, told, mixed>>

\* The call asks, under the lock: things may have moved since it read. One with nothing to answer with waits a moment
\* for the look and then answers without a verdict, which changes nothing here.
CallAsks ==
    LET known == kept # None /\ (Mode = "anyaddress" \/ kept.against = call)
        starts == (~known \/ old) /\ call \notin under
    IN
    /\ call # "none"
    /\ starts => Len(looks) < Most
    /\ call' = "none"
    /\ mixed' = (mixed \/ (known /\ kept.against # call))
    /\ looks' = IF starts THEN Append(looks, Began(call, TRUE)) ELSE looks
    /\ under' = IF starts THEN under \cup {call} ELSE under
    /\ UNCHANGED <<dns, production, added, kept, old, changes, told>>

LookReads(at) ==
    /\ at \in 1..Len(looks)
    /\ looks[at].verified = "unread"
    /\ looks' = [looks EXCEPT ![at].verified = IF dns = looks[at].against THEN "yes" ELSE "no"]
    /\ UNCHANGED <<dns, production, added, under, kept, old, call, changes, told, mixed>>

LookEnds(at) ==
    /\ at \in 1..Len(looks)
    /\ looks[at].verified # "unread"
    /\ LET look == looks[at]
           keeps == /\ Mode = "unordered" \/ ~look.passed
                    /\ Mode = "remembers" \/ ~look.before
           passed == [i \in 1..Len(looks) |->
                         [looks[i] EXCEPT !.passed = @ \/ (keeps /\ i < at)]]
       IN /\ looks' = SubSeq(passed, 1, at - 1) \o SubSeq(passed, at + 1, Len(looks))
          /\ under' = Over(look)
          /\ kept' = IF keeps
                     THEN [against |-> look.against, right |-> look.verified, before |-> look.before]
                     ELSE kept
          /\ old' = IF keeps THEN FALSE ELSE old
          /\ told' = (told \/ (keeps /\ look.since))
    /\ UNCHANGED <<dns, production, added, call, changes, mixed>>

\* A panic, or the caller of a look that a person waits for is gone.
LookDies(at) ==
    /\ at \in 1..Len(looks)
    /\ changes < Changes
    /\ changes' = changes + 1
    /\ looks' = Without(at)
    /\ under' = IF Mode = "leaks" THEN under ELSE Over(looks[at])
    /\ UNCHANGED <<dns, production, added, kept, old, call, told, mixed>>

TwentySeconds ==
    /\ kept # None
    /\ ~old
    /\ old' = TRUE
    /\ UNCHANGED <<dns, production, added, looks, under, kept, call, changes, told, mixed>>

\* Nobody asked for a day.
ADay ==
    /\ kept # None
    /\ old
    /\ looks = <<>>
    /\ kept' = None
    /\ old' = FALSE
    /\ UNCHANGED <<dns, production, added, looks, under, call, changes, told, mixed>>

Next ==
    \/ DnsChanges \/ ProductionMoves \/ Removed \/ Added \/ Listed
    \/ CallReads \/ CallAsks
    \/ \E at \in 1..Most : LookReads(at) \/ LookEnds(at) \/ LookDies(at)
    \/ TwentySeconds \/ ADay

\* Calls keep coming, time passes, and every look ends: the oldest one does, and then the next is the oldest.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(CallReads) /\ SF_vars(CallAsks)
    /\ WF_vars(LookReads(1)) /\ WF_vars(LookEnds(1))
    /\ WF_vars(TwentySeconds)

\* A call is never answered with a verdict made against another address than the one it read.
OwnAddress == ~mixed

\* No two looks on the side at one domain and address at once.
OneLook ==
    \A i, j \in 1..Len(looks) :
        (/\ looks[i].side /\ looks[j].side
         /\ ~looks[i].before /\ ~looks[j].before
         /\ looks[i].against = looks[j].against) => i = j

\* Nothing found before the domain was removed is kept after.
GoneStaysGone == ~kept.before

True == IF dns = production THEN "yes" ELSE "no"

\* Once a look begun since the last change was kept, no older one brings back what was.
NeverBack == (told /\ kept.against = production) => kept.right = True

\* Once nothing changes any more, what is answered is and stays what DNS says. A call that read the domain before it was
\* removed may leave a verdict after: it shows nowhere, and goes in a day.
ComesRight == <>[](added /\ kept.against = production => kept.right = True)
KeepsLooking == []<>(~added \/ (kept.against = production /\ kept.right = True))
=============================================================================
