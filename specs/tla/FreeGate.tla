------------------------------ MODULE FreeGate ------------------------------
(***************************************************************************)
(* A team with no card has one app live at a time (decision 0087;          *)
(* crates/application/src/free_gate.rs).                                   *)
(*                                                                         *)
(* A person or a push asks for deploys, each of one app (a project's       *)
(* branch), any number of them before one is live. The team's servers each *)
(* take one, build it and report it at any time, two of them at once. Its  *)
(* project may be deleted, its plan start and lapse, and the control plane *)
(* stop, between any two steps.                                            *)
(*                                                                         *)
(* Mode "correct": a deploy is judged as it is asked for, again as a       *)
(* server takes it, and again as it ends built, by what is live then: that *)
(* last time in its team's turn (BillingStore::lock_billing), which it     *)
(* holds until it is live. "queued", as it was before: judged only as it   *)
(* is asked for. "taken": judged again as a server takes it and not as it  *)
(* ends. "unlocked": judged as it ends too, with no turn, so two may be    *)
(* judged before either is live.                                           *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Apps,       \* the apps the team may deploy; one made after another is deleted is another app
    Deploys,    \* the deploys it may ask for, each once
    Of,         \* Of[d]: the app deploy d is of
    Mode

VARIABLES
    state,      \* state[d]: where deploy d is
    turn,       \* the deploy that holds the team's turn
    plan,       \* "none", "on" or "lapsed"
    deleted,    \* the apps whose project is deleted
    free,       \* the apps live now that went live while no plan was on
    stopped     \* whether the control plane has stopped, which it does once

vars == <<state, turn, plan, deleted, free, stopped>>

None == "none"

\* "ending" was let go live with no plan on, and "paid" with one on; both are live in a later step.
States == {"unasked", "queued", "building", "ending", "paid", "live", "failed", "refused", "gone"}

Init ==
    /\ state = [d \in Deploys |-> "unasked"]
    /\ turn = None
    /\ plan = "none"
    /\ deleted = {}
    /\ free = {}
    /\ stopped = FALSE

Live == {Of[d] : d \in {e \in Deploys : state[e] = "live"}}

Ask(d) ==
    /\ state[d] = "unasked"
    /\ Of[d] \notin deleted
    /\ plan = "on" \/ (plan = "none" /\ Live = {})
    /\ state' = [state EXCEPT ![d] = "queued"]
    /\ UNCHANGED <<turn, plan, deleted, free, stopped>>

\* Whether a deploy asked for already goes on: on the plan, while nothing is live, or as a deploy of an app that is.
GoesOn(d) == plan = "on" \/ Live = {} \/ Of[d] \in Live

Take(d) ==
    /\ state[d] = "queued"
    /\ state' = [state EXCEPT ![d] = IF Mode = "queued" \/ GoesOn(d) THEN "building" ELSE "refused"]
    /\ UNCHANGED <<turn, plan, deleted, free, stopped>>

Fail(d) ==
    /\ state[d] = "building"
    /\ state' = [state EXCEPT ![d] = "failed"]
    /\ UNCHANGED <<turn, plan, deleted, free, stopped>>

\* The build ends well, and is judged: at once on the plan, and otherwise in the team's turn, kept until it is live.
End(d) ==
    /\ state[d] = "building"
    /\ LET takesTurn == Mode = "correct" /\ plan # "on"
           on == Mode \in {"queued", "taken"} \/ GoesOn(d)
       IN  /\ takesTurn => turn = None
           /\ state' = [state EXCEPT ![d] =
                            IF ~on THEN "refused" ELSE IF plan = "on" THEN "paid" ELSE "ending"]
           /\ turn' = IF takesTurn /\ on THEN d ELSE turn
    /\ UNCHANGED <<plan, deleted, free, stopped>>

LetGo(d) == IF turn = d THEN None ELSE turn

\* The deployment is ready, and served; and its turn is over.
GoLive(d) ==
    /\ state[d] \in {"ending", "paid"}
    /\ state' = [state EXCEPT ![d] = "live"]
    /\ free' = IF state[d] = "ending" /\ Of[d] \notin Live THEN free \cup {Of[d]} ELSE free
    /\ turn' = LetGo(d)
    /\ UNCHANGED <<plan, deleted, stopped>>

\* The control plane stops between the two, which lets go of the turn. The server reports the build again, as it does
\* when it is told that too many wait for a turn: nothing of the deploy has changed then, so it is no step here.
Stop(d) ==
    /\ ~stopped
    /\ stopped' = TRUE
    /\ state[d] \in {"ending", "paid"}
    /\ state' = [state EXCEPT ![d] = "building"]
    /\ turn' = LetGo(d)
    /\ UNCHANGED <<plan, deleted, free>>

Delete(a) ==
    /\ a \notin deleted
    /\ deleted' = deleted \cup {a}
    /\ state' = [d \in Deploys |-> IF Of[d] = a /\ state[d] # "unasked" THEN "gone" ELSE state[d]]
    /\ turn' = IF turn # None /\ Of[turn] = a THEN None ELSE turn
    /\ free' = free \ {a}
    /\ UNCHANGED <<plan, stopped>>

Pay == plan # "on" /\ plan' = "on" /\ UNCHANGED <<state, turn, deleted, free, stopped>>
Lapse == plan = "on" /\ plan' = "lapsed" /\ UNCHANGED <<state, turn, deleted, free, stopped>>

Next ==
    \/ \E d \in Deploys : Ask(d) \/ Take(d) \/ Fail(d) \/ End(d) \/ GoLive(d) \/ Stop(d)
    \/ \E a \in Apps : Delete(a)
    \/ Pay \/ Lapse

Spec == Init /\ [][Next]_vars /\ \A d \in Deploys : WF_vars(Take(d)) /\ WF_vars(End(d)) /\ WF_vars(GoLive(d))

-----------------------------------------------------------------------------
TypeOK ==
    /\ state \in [Deploys -> States]
    /\ turn \in Deploys \cup {None}
    /\ plan \in {"none", "on", "lapsed"}
    /\ deleted \subseteq Apps
    /\ free \subseteq Apps
    /\ stopped \in BOOLEAN

\* However deploys are asked for, built and deleted, one app at a time is live that went live with no plan on.
OneFreeApp == Cardinality(free) <= 1

\* A deploy is held back only while another app is live: never with none, so the place comes back with the app that held it.
HeldForAnother ==
    [][\A d \in Deploys : state'[d] = "refused" /\ state[d] # "refused" => Live # {} /\ Of[d] \notin Live]_vars

\* Nothing that is live is taken down: not by a plan that lapsed, nor by another app that went live.
StaysLive == [][\A d \in Deploys : state[d] = "live" => state'[d] = "live" \/ Of[d] \in deleted']_vars

\* Every deploy accepted comes to an end that is said: none waits for a card unseen.
Ends == \A d \in Deploys : state[d] = "queued" ~> state[d] \in {"live", "failed", "refused", "gone"}
=============================================================================
