----------------------------- MODULE FreezeWake -----------------------------
(***************************************************************************)
(* Freezing an idle app and waking it, on one server (decision 0017).      *)
(*                                                                         *)
(* The router sees every request, so it decides when the app is idle and  *)
(* asks the agent to freeze it; from then on it holds new requests, and   *)
(* the next one makes it ask the agent to wake the app. The agent alone   *)
(* stops and starts the app's process, and keeps on disk which apps are   *)
(* frozen, so its reconcile loop never starts a frozen one again. The     *)
(* router has one command out per app at a time. Every command carries    *)
(* the router's boot: a router that restarts says hello first, and the    *)
(* agent ignores anything an earlier boot sent once it has answered that. *)
(*                                                                         *)
(* The agent restarts too (an upgrade, a crash): the apps keep running and *)
(* its record of what is frozen is on disk, but it has heard no hello     *)
(* since it started, and the commands out lose their connection. It       *)
(* answers a command then with `unheard`, and the router says hello again *)
(* and sends the command once more; a command of a boot other than the    *)
(* one it heard last is `stale`, and nothing is done.                     *)
(*                                                                         *)
(* The router's modes change only through `GoMode`, which takes only the  *)
(* steps in `ModeTransitions` (between the BEGIN and END markers), which  *)
(* crates/domain/src/wake_conformance.rs holds equal to the Rust table.   *)
(*                                                                         *)
(* Assumption: the app does not crash (a crash drops what it was serving  *)
(* whatever Weft does).                                                    *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Requests,   \* requests that may arrive, each once
    MaxBoots,   \* how many times the router may start (1: it never restarts)
    Naive,      \* TRUE: the agent freezes the app on its own idle timer instead
    Forgetful,  \* TRUE: the agent's reconcile loop starts a frozen app again
    Unordered,  \* TRUE: the router sends a wake before its freeze is answered
    Unfenced,   \* TRUE: the agent acts on commands of a router boot that is gone
    MaxAgentBoots, \* how many times the agent may start (1: it never restarts)
    Deaf,       \* TRUE: the router takes `unheard` as `stale`, and never says hello again
    Leaky       \* TRUE: a request whose visitor leaves while it is held stays counted as held

VARIABLES
    mode,      \* the router's view of the app: "starting", "open", "frozen" or "waking"
    busy,      \* the router has a command out that is not answered yet
    boot,      \* the router's current boot
    req,       \* req[r]: "new", "held", "forwarded", "inapp", "served", "retry" or "gone"
    pending,   \* commands sent and not yet taken by the agent: <<kind, boot>>
    heard,     \* the newest boot the agent has answered a hello from since it started; 0: none
    frozen,    \* the agent's record, on disk, that the app is frozen
    proc,      \* the app's process: "up" or "down"
    again,     \* the command the router sends again once its hello is answered, or "none"
    agentBoot  \* how many times the agent has started

vars == <<mode, busy, boot, req, pending, heard, frozen, proc, again, agentBoot>>

Kinds == {"hello", "freeze", "wake"}

Modes == {"starting", "open", "frozen", "waking"}

\* BEGIN TRANSITIONS
ModeTransitions == {
    <<"starting", "Hello", "open">>,
    <<"starting", "HelloFrozen", "frozen">>,
    <<"open", "Idle", "frozen">>,
    <<"frozen", "Wake", "waking">>,
    <<"waking", "Woken", "open">>,
    <<"waking", "WakeFailed", "frozen">>,
    <<"starting", "Restart", "starting">>,
    <<"open", "Restart", "starting">>,
    <<"frozen", "Restart", "starting">>,
    <<"waking", "Restart", "starting">>
}
\* END TRANSITIONS

\* A change of the router's mode, only if the table has it.
GoMode(event, to) == <<mode, event, to>> \in ModeTransitions /\ mode' = to

TypeOK ==
    /\ mode \in Modes
    /\ busy \in BOOLEAN
    /\ boot \in 1..MaxBoots
    /\ req \in [Requests -> {"new", "held", "forwarded", "inapp", "served", "retry", "gone"}]
    /\ pending \subseteq (Kinds \X (1..MaxBoots))
    /\ heard \in 0..MaxBoots
    /\ frozen \in BOOLEAN
    /\ proc \in {"up", "down"}
    /\ again \in {"none", "freeze", "wake"}
    /\ agentBoot \in 1..MaxAgentBoots

Init ==
    /\ mode = "open"
    /\ busy = FALSE
    /\ boot = 1
    /\ req = [r \in Requests |-> "new"]
    /\ pending = {}
    /\ heard = 1
    /\ frozen = FALSE
    /\ proc = "up"
    /\ again = "none"
    /\ agentBoot = 1

InFlight == {r \in Requests : req[r] \in {"forwarded", "inapp"}}
Held == {r \in Requests : req[r] = "held"}

\* The requests the router counts as held, which is what it decides by.
Counted == Held \cup {r \in Requests : Leaky /\ req[r] = "gone"}

\* Held requests go to the app once it is open.
Release(open) == [r \in Requests |-> IF req[r] = "held" /\ open THEN "forwarded" ELSE req[r]]

(***************************************************************************)
(* Requests, at the router                                                  *)
(***************************************************************************)

\* A request arrives: forwarded while the app is open, held otherwise.
Arrive(r) ==
    /\ req[r] = "new"
    /\ req' = [req EXCEPT ![r] = IF mode = "open" THEN "forwarded" ELSE "held"]
    /\ UNCHANGED <<mode, busy, boot, pending, heard, frozen, proc, again, agentBoot>>

\* The app accepts a forwarded request.
Accept(r) ==
    /\ req[r] = "forwarded"
    /\ proc = "up"
    /\ req' = [req EXCEPT ![r] = "inapp"]
    /\ UNCHANGED <<mode, busy, boot, pending, heard, frozen, proc, again, agentBoot>>

\* The app answers.
Finish(r) ==
    /\ req[r] = "inapp"
    /\ proc = "up"
    /\ req' = [req EXCEPT ![r] = "served"]
    /\ UNCHANGED <<mode, busy, boot, pending, heard, frozen, proc, again, agentBoot>>

\* The router's hard limit: a held request gets a retryable 503.
GiveUp(r) ==
    /\ req[r] = "held"
    /\ req' = [req EXCEPT ![r] = "retry"]
    /\ UNCHANGED <<mode, busy, boot, pending, heard, frozen, proc, again, agentBoot>>

\* The visitor of a held request leaves (a tab closed while the app wakes), and the request with them.
Leave(r) ==
    /\ req[r] = "held"
    /\ req' = [req EXCEPT ![r] = "gone"]
    /\ UNCHANGED <<mode, busy, boot, pending, heard, frozen, proc, again, agentBoot>>

(***************************************************************************)
(* The router's commands                                                    *)
(***************************************************************************)

\* Nothing in flight, nothing held, nothing out: the app is idle. From here on new requests are held.
Freeze ==
    /\ ~Naive
    /\ mode = "open"
    /\ ~busy
    /\ InFlight = {}
    /\ Counted = {}
    /\ GoMode("Idle", "frozen")
    /\ busy' = TRUE
    /\ pending' = pending \cup {<<"freeze", boot>>}
    /\ UNCHANGED <<boot, req, heard, frozen, proc, again, agentBoot>>

\* A request waits on a frozen app: wake it, once the freeze is answered.
Wake ==
    /\ mode = "frozen"
    /\ Held # {}
    /\ ~busy \/ Unordered
    /\ GoMode("Wake", "waking")
    /\ busy' = TRUE
    /\ pending' = pending \cup {<<"wake", boot>>}
    /\ UNCHANGED <<boot, req, heard, frozen, proc, again, agentBoot>>

\* The router restarts. Its visitors' connections are cut (they may retry), it forgets the app, and it
\* says hello before it serves anything.
Restart ==
    /\ boot < MaxBoots
    /\ boot' = boot + 1
    /\ GoMode("Restart", "starting")
    /\ busy' = TRUE
    /\ req' = [r \in Requests |-> IF req[r] \in {"held", "forwarded", "inapp"} THEN "retry" ELSE req[r]]
    /\ pending' = pending \cup {<<"hello", boot + 1>>}
    /\ again' = "none"
    /\ UNCHANGED <<heard, frozen, proc, agentBoot>>

(***************************************************************************)
(* The agent                                                                *)
(***************************************************************************)

\* Whether the agent acts on a command of boot `b`, and what it answers: `done`; `unheard`, when it has heard
\* no hello since it started; or `stale`, from a boot other than the one it heard last.
Current(b) == b = heard \/ Unfenced
Answer(b) == IF Current(b) THEN "done" ELSE IF heard = 0 THEN "unheard" ELSE "stale"

\* The router, answered `unheard`, says hello again, and sends the command once more when that is answered.
SayAgain(b, answer) == answer = "unheard" /\ b = boot /\ ~Deaf

\* Hello: the agent now answers this boot. The router, answered, reads the agent's record and serves; or, if it
\* said hello again, sends its command once more.
AgentHello(b) ==
    /\ <<"hello", b>> \in pending
    /\ heard' = IF b > heard THEN b ELSE heard
    /\ IF b = boot /\ again # "none"
       THEN /\ pending' = (pending \ {<<"hello", b>>}) \cup {<<again, b>>}
            /\ again' = "none"
            /\ UNCHANGED <<mode, busy, req>>
       ELSE /\ pending' = pending \ {<<"hello", b>>}
            /\ UNCHANGED again
            /\ IF b = boot
               THEN /\ IF frozen THEN GoMode("HelloFrozen", "frozen") ELSE GoMode("Hello", "open")
                    /\ busy' = FALSE
                    /\ req' = Release(~frozen)
               ELSE UNCHANGED <<mode, busy, req>>
    /\ UNCHANGED <<boot, frozen, proc, agentBoot>>

\* Freeze: recorded on disk, then the process stopped. Only the router that asked hears the answer; one that is
\* not carried out leaves the router's mode as it was ("frozen": the next request wakes it, finding it up).
AgentFreeze(b) ==
    /\ <<"freeze", b>> \in pending
    /\ LET answer == Answer(b) IN
       /\ IF answer = "done"
          THEN /\ frozen' = TRUE
               /\ proc' = "down"
          ELSE UNCHANGED <<frozen, proc>>
       /\ IF SayAgain(b, answer)
          THEN /\ pending' = (pending \ {<<"freeze", b>>}) \cup {<<"hello", b>>}
               /\ again' = "freeze"
               /\ UNCHANGED busy
          ELSE /\ pending' = pending \ {<<"freeze", b>>}
               /\ busy' = IF b = boot THEN FALSE ELSE busy
               /\ UNCHANGED again
    /\ UNCHANGED <<mode, boot, req, heard, agentBoot>>

\* Wake: start the process (which may fail), then clear the record. A failed start, or a wake not carried out,
\* leaves it frozen, and the router answers what it held with a retryable error.
AgentWake(b) ==
    /\ <<"wake", b>> \in pending
    /\ LET answer == Answer(b) IN
       \E started \in BOOLEAN :
        LET up == answer = "done" /\ (proc = "up" \/ started)
        IN /\ IF answer = "done"
              THEN /\ proc' = IF up THEN "up" ELSE "down"
                   /\ frozen' = ~up
              ELSE UNCHANGED <<frozen, proc>>
           /\ IF SayAgain(b, answer)
              THEN /\ pending' = (pending \ {<<"wake", b>>}) \cup {<<"hello", b>>}
                   /\ again' = "wake"
                   /\ UNCHANGED <<busy, mode, req>>
              ELSE /\ pending' = pending \ {<<"wake", b>>}
                   /\ UNCHANGED again
                   /\ IF b = boot
                      THEN /\ busy' = FALSE
                           /\ IF up THEN GoMode("Woken", "open") ELSE GoMode("WakeFailed", "frozen")
                           /\ req' = [r \in Requests |->
                                        IF req[r] = "held" THEN (IF up THEN "forwarded" ELSE "retry") ELSE req[r]]
                      ELSE UNCHANGED <<busy, mode, req>>
    /\ UNCHANGED <<boot, heard, agentBoot>>

\* The agent restarts. The apps keep running and the frozen record stays on disk, but it has heard no hello, and
\* the commands out lose their connection: the router asks again for a hello it is waiting on, and takes a lost
\* freeze or wake as one not carried out.
AgentRestart ==
    /\ agentBoot < MaxAgentBoots
    /\ agentBoot' = agentBoot + 1
    /\ heard' = 0
    /\ again' = "none"
    /\ IF mode = "starting"
       THEN /\ pending' = {<<"hello", boot>>}
            /\ UNCHANGED <<mode, busy, req>>
       ELSE /\ pending' = {}
            /\ busy' = FALSE
            /\ IF busy /\ mode = "waking"
               THEN /\ GoMode("WakeFailed", "frozen")
                    /\ req' = [r \in Requests |-> IF req[r] = "held" THEN "retry" ELSE req[r]]
               ELSE UNCHANGED <<mode, req>>
    /\ UNCHANGED <<boot, frozen, proc>>

\* The reconcile loop starts what should run: never a frozen app.
Reconcile ==
    /\ proc = "down"
    /\ ~frozen \/ Forgetful
    /\ proc' = "up"
    /\ UNCHANGED <<mode, busy, boot, req, pending, heard, frozen, again, agentBoot>>

\* The naive design: the agent stops the app when its own idle timer runs out, whatever the router does.
IdleTimer ==
    /\ Naive
    /\ proc = "up"
    /\ frozen' = TRUE
    /\ proc' = "down"
    /\ UNCHANGED <<mode, busy, boot, req, pending, heard, again, agentBoot>>

Next ==
    \/ \E r \in Requests : Arrive(r) \/ Accept(r) \/ Finish(r) \/ GiveUp(r) \/ Leave(r)
    \/ Freeze \/ Wake \/ Restart
    \/ \E b \in 1..MaxBoots : AgentHello(b) \/ AgentFreeze(b) \/ AgentWake(b)
    \/ AgentRestart \/ Reconcile \/ IdleTimer

\* Nothing that answers requests is left waiting on itself. The hard limit (GiveUp) gets no fairness: held
\* requests must be answered by the protocol, not by the timeout.
Fairness ==
    /\ WF_vars(Wake)
    /\ \A b \in 1..MaxBoots : WF_vars(AgentHello(b)) /\ WF_vars(AgentFreeze(b)) /\ WF_vars(AgentWake(b))
    /\ \A r \in Requests : WF_vars(Accept(r)) /\ WF_vars(Finish(r))

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* What must hold                                                           *)
(***************************************************************************)

\* The process is never stopped under a request sent to it or being served by it.
NoneDropped == \A r \in Requests : req[r] \in {"forwarded", "inapp"} => proc = "up"

\* A frozen app stays stopped until it is woken: freezing frees its memory.
FrozenStaysDown == frozen => proc = "down"

\* An open app with no request held or in flight may be frozen, whatever became of the requests before: one counted for
\* ever keeps the app's memory for as long as the router runs.
IdleMayFreeze == (~Naive /\ mode = "open" /\ ~busy /\ InFlight = {} /\ Held = {}) => ENABLED Freeze

\* Every held request is served or gets a retryable error, unless its visitor leaves first.
HeldAnswered == \A r \in Requests : req[r] = "held" ~> req[r] \in {"served", "retry", "gone"}

\* A command the router sends an agent that has restarted is carried out in the end: the agent comes to hear
\* the router again, rather than refusing everything it asks until the router restarts.
HeardAgain == (busy /\ heard = 0) ~> heard = boot
=============================================================================
