----------------------------- MODULE GoingLive -----------------------------
(***************************************************************************)
(* What a page that watches a deploy of production shows, and when it may  *)
(* stop asking.                                                            *)
(*                                                                         *)
(* The control plane keeps that a build is ready first and moves           *)
(* production to it after (`finish`, crates/application/src/deployments.rs *)
(* and Deploys.tla): at once, or a minute later where it stopped between   *)
(* the two. A person may roll back or promote another meanwhile, and then  *)
(* it never goes live by itself. A page, or an agent that waits for its    *)
(* deploy, reads how it stands at any moment, each read of one moment, and *)
(* reads again only while what it read says that more is to come.          *)
(***************************************************************************)

CONSTANT
    AsksWhile   \* "going": it builds, or is still to go live; "building": it builds; "not-live": it is not live

VARIABLES
    status,     \* the deployment as the control plane keeps it
    live,       \* production serves it
    held,       \* a person put production elsewhere, and it waits for one
    shown,      \* what the page read last
    asks        \* the page will read again

vars == <<status, live, held, shown, asks>>

\* What the API answers: `going_live` is what `promote_finished` would do now.
Answer == [status |-> status, live |-> live, going |-> status = "ready" /\ ~live /\ ~held]

Answers == [status: {"building", "ready", "failed"}, live: BOOLEAN, going: BOOLEAN]

Again(read) ==
    CASE AsksWhile = "going" -> read.status = "building" \/ read.going
      [] AsksWhile = "building" -> read.status = "building"
      [] AsksWhile = "not-live" -> ~read.live

TypeOK ==
    /\ status \in {"building", "ready", "failed"}
    /\ live \in BOOLEAN
    /\ held \in BOOLEAN
    /\ shown \in Answers
    /\ asks \in BOOLEAN

Init ==
    /\ status = "building"
    /\ live = FALSE
    /\ held = FALSE
    /\ shown = Answer
    /\ asks = TRUE

BuildEnds ==
    /\ status = "building"
    /\ status' \in {"ready", "failed"}
    /\ UNCHANGED <<live, held, shown, asks>>

\* By the control plane that kept it ready, or by whoever hears of it again.
GoesLive ==
    /\ status = "ready" /\ ~live /\ ~held
    /\ live' = TRUE
    /\ UNCHANGED <<status, held, shown, asks>>

PersonHolds ==
    /\ ~live /\ ~held
    /\ held' = TRUE
    /\ UNCHANGED <<status, live, shown, asks>>

Read ==
    /\ asks
    /\ shown' = Answer
    /\ asks' = Again(shown')
    /\ UNCHANGED <<status, live, held>>

Next == BuildEnds \/ GoesLive \/ PersonHolds \/ Read

Spec == Init /\ [][Next]_vars /\ WF_vars(BuildEnds) /\ WF_vars(GoesLive) /\ WF_vars(Read)

-----------------------------------------------------------------------------
\* A page that asks no more shows the deployment as it stays.
StopsOnTheTruth == ~asks => shown.status = status /\ shown.live = live

\* Once production serves it, the page says so, without being loaded again.
SaysItIsLive == live ~> shown.live

\* No page asks for ever about a deploy that is over.
StopsAsking == <>[]~asks
=============================================================================
