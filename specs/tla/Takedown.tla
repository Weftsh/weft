------------------------------ MODULE Takedown ------------------------------
(***************************************************************************)
(* Taking an app down, and putting it back (decision 0089; AbuseStore,     *)
(* crates/ports/src/abuse.rs, both stores, and the zone in                 *)
(* crates/application/src/names.rs).                                       *)
(*                                                                         *)
(* The operator takes a project down and restores it whenever they like.   *)
(* The reputation check, on every control plane, takes down a project      *)
(* whose address Web Risk lists, unless the operator restored it. Control  *)
(* planes keep Weft's DNS true in passes: each reads where apps run, then  *)
(* publishes, with other planes part way through their own. A deploy that  *)
(* was let through before the takedown may still go live after it, and    *)
(* Web Risk lists and unlists the address as it likes.                     *)
(* The project's team is told of each change in its activity log.          *)
(*                                                                         *)
(* Mode "correct": the zone is worked out leaving out what is taken down,  *)
(* and the check's takedown is one write the store makes only while the    *)
(* project is neither down nor restored. "stale": the check reads the      *)
(* project, then writes in a later step whatever happened between.         *)
(* "imperative": a takedown removes the name from DNS once, and the zone   *)
(* is worked out from where apps run alone. "split": the check's takedown, *)
(* and a restore, are told to the team after they are made, by a store     *)
(* that may fail between the two.                                          *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Planes,     \* control planes keeping DNS true
    Checkers,   \* control planes running the reputation check
    Mode

VARIABLES
    down,       \* the project is taken down
    cleared,    \* the operator restored it, and so vouches for it
    by,         \* who took it down: "operator", "check", or "none" while it is up
    listed,     \* Web Risk lists its address
    told,       \* what its team was last told: that it is down, or not
    live,       \* it has something in production
    published,  \* its name is in Weft's DNS
    seen,       \* seen[pl]: whether plane pl's pass, as it read, wants the name published
    npc,        \* npc[pl]: "idle", or "read" between reading and publishing
    saw,        \* saw[c]: whether checker c, in mode "stale", read it as listed, up and not restored
    cpc         \* cpc[c]: "idle", or "read" between reading and writing

vars == <<down, cleared, by, listed, told, live, published, seen, npc, saw, cpc>>

Init ==
    /\ down = FALSE /\ cleared = FALSE /\ by = "none"
    /\ listed = FALSE /\ told = FALSE /\ live = FALSE /\ published = FALSE
    /\ seen = [pl \in Planes |-> FALSE] /\ npc = [pl \in Planes |-> "idle"]
    /\ saw = [c \in Checkers |-> FALSE] /\ cpc = [c \in Checkers |-> "idle"]

\* Whether the zone, worked out now, has the name.
Wanted == live /\ (Mode = "imperative" \/ ~down)

\* What the team is told of a change whose word is kept with it: always, but in mode "split".
Says(what) == told' \in (IF Mode = "split" THEN {what, told} ELSE {what})

\* The operator takes it down: in mode "imperative", its name is removed from DNS there and then. The word is written
\* after the change: where that fails the operator hears so, and asks again, which takes it down however it stands.
TakeDown ==
    /\ down' = TRUE /\ by' = "operator" /\ cleared' = FALSE
    /\ told' \in {TRUE, told}
    /\ published' = IF Mode = "imperative" THEN FALSE ELSE published
    /\ UNCHANGED <<listed, live, seen, npc, saw, cpc>>

\* The operator puts it back, vouching for it. Asked again, it is not down, and there is nothing to tell.
Restore ==
    /\ down
    /\ down' = FALSE /\ by' = "none" /\ cleared' = TRUE
    /\ Says(FALSE)
    /\ UNCHANGED <<listed, live, published, seen, npc, saw, cpc>>

GoLive ==
    /\ ~live
    /\ live' = TRUE
    /\ UNCHANGED <<down, cleared, by, listed, published, seen, npc, saw, cpc, told>>

Listing ==
    /\ listed' = ~listed
    /\ UNCHANGED <<down, cleared, by, live, published, seen, npc, saw, cpc, told>>

\* The check's takedown as the store makes it: one write, only while it is up and nobody restored it.
CheckTakeDown(c) ==
    /\ Mode # "stale"
    /\ listed /\ ~down /\ ~cleared
    /\ down' = TRUE /\ by' = "check"
    /\ Says(TRUE)
    /\ UNCHANGED <<cleared, listed, live, published, seen, npc, saw, cpc>>

\* Mode "stale": the check reads ...
CheckRead(c) ==
    /\ Mode = "stale"
    /\ cpc[c] = "idle"
    /\ saw' = [saw EXCEPT ![c] = listed /\ ~down /\ ~cleared]
    /\ cpc' = [cpc EXCEPT ![c] = "read"]
    /\ UNCHANGED <<down, cleared, by, listed, live, published, seen, npc, told>>

\* ... and writes what it read, later.
CheckWrite(c) ==
    /\ cpc[c] = "read"
    /\ cpc' = [cpc EXCEPT ![c] = "idle"]
    /\ IF saw[c] THEN down' = TRUE /\ by' = "check" /\ told' = TRUE ELSE UNCHANGED <<down, by, told>>
    /\ UNCHANGED <<cleared, listed, live, published, seen, npc, saw>>

\* A pass reads where apps run, and what is taken down ...
PassRead(pl) ==
    /\ npc[pl] = "idle"
    /\ seen' = [seen EXCEPT ![pl] = Wanted]
    /\ npc' = [npc EXCEPT ![pl] = "read"]
    /\ UNCHANGED <<down, cleared, by, listed, live, published, saw, cpc, told>>

\* ... and brings DNS to what it read.
PassPublish(pl) ==
    /\ npc[pl] = "read"
    /\ published' = seen[pl]
    /\ npc' = [npc EXCEPT ![pl] = "idle"]
    /\ UNCHANGED <<down, cleared, by, listed, live, seen, saw, cpc, told>>

Next ==
    \/ TakeDown \/ Restore \/ GoLive \/ Listing
    \/ \E c \in Checkers : CheckTakeDown(c) \/ CheckRead(c) \/ CheckWrite(c)
    \/ \E pl \in Planes : PassRead(pl) \/ PassPublish(pl)

\* Every control plane goes on making passes, every half minute.
Spec == Init /\ [][Next]_vars /\ \A pl \in Planes : WF_vars(PassRead(pl)) /\ WF_vars(PassPublish(pl))

-----------------------------------------------------------------------------
TypeOK ==
    /\ down \in BOOLEAN /\ cleared \in BOOLEAN /\ listed \in BOOLEAN
    /\ told \in BOOLEAN /\ live \in BOOLEAN /\ published \in BOOLEAN
    /\ by \in {"operator", "check", "none"}
    /\ seen \in [Planes -> BOOLEAN] /\ npc \in [Planes -> {"idle", "read"}]
    /\ saw \in [Checkers -> BOOLEAN] /\ cpc \in [Checkers -> {"idle", "read"}]

\* Who took it down is said while it is down, and only then.
SaysWho == down <=> by # "none"

\* The check never takes down a project the operator restored: only the operator does that.
OperatorHasTheLastWord == cleared => ~down

\* A team whose app the check took down was told so, and one whose app was put back was told that. No later look or
\* repeated request finds the change still to be made, so nothing else would tell it.
TeamIsTold ==
    /\ by = "check" => told
    /\ cleared /\ ~down => ~told

\* A project taken down leaves DNS, however passes and deploys interleave with the takedown.
LeavesDNS == down ~> (~published \/ ~down)

\* A project put back, with something live, has its name again.
ComesBack == (live /\ ~down) ~> (published \/ down)
=============================================================================
