---------------------------- MODULE ServicePorts ----------------------------
(* The port a service keeps on its server, and the file that names it for  *)
(* the router (issue #2092; bins/agent/src/services/ports.rs, claims.rs).  *)
(*                                                                         *)
(* The service's own thread chooses its port, starts it, says that it      *)
(* listens, and says that it ended. The house-keeping lists what runs, and *)
(* a step later takes out of the file what an earlier agent named there    *)
(* and no longer runs. An app is given a port, another program takes one,  *)
(* and the agent restarts, all at any moment.                              *)
(*                                                                         *)
(* Mode "careful" is the agent. "stopped": an app is kept from a service's *)
(* port only while the service runs. "busy": a service whose port is taken *)
(* gets another, without a look whether it is the one that has it.         *)
(* "leaves": a service gets another port while the file names the old one. *)
(* "trusts": the house-keeping takes out whatever its list does not have.  *)
(* "once": it looks at what the earlier agent named once, and no more.     *)
EXTENDS Naturals

CONSTANTS Ports, None, Mode

VARIABLES
    given,  \* the port the service keeps, on disk before it counts
    named,  \* the port the router's file names for it
    found,  \* the file named it when this agent started, and its thread has not spoken since
    run,    \* the port the service's process has
    thread, \* its thread: "idle", "chosen", "started", "said" (that it listens)
    list,   \* what the house-keeping last listed and has not acted on: "-", "runs", "gone"
    app,    \* the port an app has
    other   \* the port another program listens on

vars == <<given, named, found, run, thread, list, app, other>>

TypeOK ==
    /\ {given, named, run, app, other} \subseteq Ports \cup {None}
    /\ found \in BOOLEAN
    /\ thread \in {"idle", "chosen", "started", "said"}
    /\ list \in {"-", "runs", "gone"}

Init ==
    /\ given = None /\ named = None /\ run = None /\ app = None /\ other = None
    /\ found = FALSE /\ thread = "idle" /\ list = "-"

Free(p) == p \notin {run, app, other}

\* What the thread does with the port it has: keep it, unless another program has it and the service does not run.
Keeps == given /= None /\ (Free(given) \/ (run /= None /\ Mode /= "busy"))

Choose ==
    /\ thread = "idle"
    /\ thread' = "chosen"
    /\ \/ Keeps /\ UNCHANGED <<given, named, found>>
       \/ /\ ~Keeps
          /\ \E p \in Ports : p /= given /\ Free(p) /\ given' = p
          /\ IF Mode = "leaves" THEN UNCHANGED <<named, found>> ELSE named' = None /\ found' = FALSE
    /\ UNCHANGED <<run, list, app, other>>

\* One that runs is taken over as it is. One whose port was taken meanwhile does not start, and is tried again.
Start ==
    /\ thread = "chosen"
    /\ IF run /= None \/ Free(given)
         THEN thread' = "started" /\ run' = IF run /= None THEN run ELSE given
         ELSE thread' = "idle" /\ run' = run
    /\ UNCHANGED <<given, named, found, list, app, other>>

Say ==
    /\ thread = "started" /\ run /= None
    /\ thread' = "said" /\ named' = given /\ found' = FALSE
    /\ UNCHANGED <<given, run, list, app, other>>

Ends == run /= None /\ run' = None /\ UNCHANGED <<given, named, found, thread, list, app, other>>

SayEnded ==
    /\ thread \in {"started", "said"} /\ run = None
    /\ thread' = "idle" /\ named' = None /\ found' = FALSE
    /\ UNCHANGED <<given, run, list, app, other>>

\* It is deleted, once it is stopped.
Remove ==
    /\ thread = "idle" /\ run = None /\ given /= None
    /\ given' = None /\ named' = None /\ found' = FALSE
    /\ UNCHANGED <<run, thread, list, app, other>>

List == list = "-" /\ list' = (IF run /= None THEN "runs" ELSE "gone")
        /\ UNCHANGED <<given, named, found, run, thread, app, other>>

Settle ==
    /\ list /= "-" /\ list' = "-"
    /\ named' = IF list = "gone" /\ (found \/ Mode = "trusts") THEN None ELSE named
    /\ found' = (found /\ list = "runs" /\ Mode /= "once")
    /\ UNCHANGED <<given, run, thread, app, other>>

\* The agent restarts. What runs goes on.
Restart ==
    /\ thread' = "idle" /\ list' = "-" /\ found' = (named /= None)
    /\ UNCHANGED <<given, named, run, app, other>>

App ==
    /\ \/ app = None /\ \E p \in Ports : Free(p) /\ (p /= given \/ Mode = "stopped") /\ app' = p
       \/ app /= None /\ app' = None
    /\ UNCHANGED <<given, named, found, run, thread, list, other>>

Other ==
    /\ \/ other = None /\ \E p \in Ports : Free(p) /\ other' = p
       \/ other /= None /\ other' = None
    /\ UNCHANGED <<given, named, found, run, thread, list, app>>

Next == Choose \/ Start \/ Say \/ Ends \/ SayEnded \/ Remove \/ List \/ Settle \/ Restart \/ App \/ Other

\* None for a thread that has nothing to do yet: an agent may be told nothing of the service. Strong for the look: however
\* often the agent restarts, one of them lives long enough to act on what it listed.
Spec == Init /\ [][Next]_vars /\ WF_vars(List) /\ SF_vars(Settle) /\ WF_vars(SayEnded)

NoPortTwice == given = None \/ given /= app
RunsOnItsOwn == run \in {None, given}
RunsAlone == run = None \/ run \notin {app, other}
HasOne == thread /= "idle" => given /= None
NamesItsOwn == named \in {None, given}
\* The file names a service that was said to listen, until its thread says that it ended.
SaidIsNamed == thread = "said" => named = given
\* One that runs stays in it, also from an earlier agent, unless it was started again and has not listened since.
StaysNamed == [][named /= None /\ named' = None => run = None \/ thread = "started"]_vars
OnlyRunningIsNamed == [][named' \in {None, named} \/ named' = run]_vars
\* It gets another port only when another program has its own and it does not run.
StaysPut == [][given /= None /\ given' \notin {None, given} => other = given /\ run = None]_vars
\* One that ended does not stay in the file, also when nobody tells this agent of it.
EndedGoes == (named /= None /\ run = None) ~> (named = None \/ run /= None)
=============================================================================
