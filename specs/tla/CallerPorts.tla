----------------------------- MODULE CallerPorts -----------------------------
(***************************************************************************)
(* Caller ports: how the router knows which app is calling a peer in a     *)
(* private network (decision 0167; bins/agent/src/caller_ports.rs,         *)
(* bins/router/src/callers.rs).                                            *)
(*                                                                         *)
(* The agent gives each app a port on the server's loopback and writes it  *)
(* in the file the router reads. The app's forwarder (pasta) sends every   *)
(* call the app makes to that port, and the router takes a call on a port  *)
(* as one from the app the port was given to. The router reads the file   *)
(* and applies it later, a step apart, then writes back what it listens on *)
(* for whom. An app runs, stops (frozen, or replaced) and runs again on    *)
(* the same port; once it is gone for good the agent takes its port back,  *)
(* and may give it to another app.                                         *)
(*                                                                         *)
(* An app here is one revision, for its calls, or one revision and one     *)
(* service it is linked to (decision 2051; bins/agent/src/service_ports.rs):*)
(* each has a port of its own, given and taken back alike.                 *)
(*                                                                         *)
(* A command (a release command, a one-off command or a cron's) is of a    *)
(* revision too, and has a forwarder of its own to the revision's port     *)
(* while it runs (bins/agent/src/command_services.rs). It is counted before*)
(* it asks for the port, until its forwarder has ended, so the port may be *)
(* its revision's although no app of it was ever started. One the router   *)
(* does not take in time fails before it starts. Where another program has *)
(* the port, a command that is alone of its revision gives it up for       *)
(* another. An agent that stops ends its commands' forwarders with it,     *)
(* which is an EndCommand or a FailCommand of each here.                   *)
(*                                                                         *)
(* Mode "careful": the agent starts an app's forwarder only once the       *)
(* router has written back that it listens on the app's port for it, and   *)
(* takes a port back only once the app's forwarder has stopped. "early":   *)
(* it takes the port back while the forwarder still runs. "eager": it      *)
(* starts the forwarder without waiting for the router's word. "uncounted":*)
(* it takes a port back by the apps alone, while a command runs.           *)
(* "told", "bound": it gives a port the router still says it listens on,   *)
(* or one it listens on and has not said so yet.                           *)
(* "hasty": a command does not wait for the router's word. "alone": a      *)
(* command gives the port up without asking whether another runs.          *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Apps,
    Ports,
    Commands,
    NoApp,
    NoPort,
    Mode

VARIABLES
    phase,      \* phase[a]: "idle", "assigned", "running", "stopped", "leaving" (port taken back, forwarder still up)
    port,       \* port[a]: the port the agent's file gives app a, or NoPort
    fwd,        \* fwd[a]: the port app a's forwarder sends to, or NoPort while it is not running
    of,         \* of[c]: the revision command c is of, from before it asks for a port until it ended, or NoApp
    cmdfwd,     \* cmdfwd[c]: the port command c's forwarder sends to, or NoPort while it does not run
    listen,     \* listen[p]: the app the router takes a call on port p to be from, or NoApp (not listening)
    snap,       \* the agent's file as the router last read it and has not yet applied, or NoApp
    told,       \* told[p]: what the router last wrote back about port p
    wrong       \* a call was taken for another app's

vars == <<phase, port, fwd, of, cmdfwd, listen, snap, told, wrong>>

cmds == <<of, cmdfwd>>

\* The commands that are app a's.
Its(a) == {c \in Commands : of[c] = a}

File == [p \in Ports |-> IF \E a \in Apps : port[a] = p THEN CHOOSE a \in Apps : port[a] = p ELSE NoApp]

TypeOK ==
    /\ phase \in [Apps -> {"idle", "assigned", "running", "stopped", "leaving"}]
    /\ port \in [Apps -> Ports \cup {NoPort}]
    /\ fwd \in [Apps -> Ports \cup {NoPort}]
    /\ of \in [Commands -> Apps \cup {NoApp}]
    /\ cmdfwd \in [Commands -> Ports \cup {NoPort}]
    /\ listen \in [Ports -> Apps \cup {NoApp}]
    /\ snap \in [Ports -> Apps \cup {NoApp}] \cup {NoApp}
    /\ told \in [Ports -> Apps \cup {NoApp}]
    /\ wrong \in BOOLEAN

Init ==
    /\ phase = [a \in Apps |-> "idle"]
    /\ port = [a \in Apps |-> NoPort]
    /\ fwd = [a \in Apps |-> NoPort]
    /\ of = [c \in Commands |-> NoApp]
    /\ cmdfwd = [c \in Commands |-> NoPort]
    /\ listen = [p \in Ports |-> NoApp]
    /\ snap = NoApp
    /\ told = [p \in Ports |-> NoApp]
    /\ wrong = FALSE

\* A port the agent may give (`Callers::pick`): no app of its file has it, nothing listens on it, and the router does not
\* say that it does. A port can be taken back from a revision nothing of which ever ran, with the router's read of it
\* still to be applied. Given at once to the app that had it before, which the router's last word still names, that app
\* would start, and the router would then take its calls for the other's.
Free(p) ==
    /\ \A b \in Apps : port[b] /= p
    /\ Mode = "told" \/ told[p] = NoApp
    /\ Mode = "bound" \/ listen[p] = NoApp

\* The agent gives an app a port, unless a command of its revision was given one.
Assign(a, p) ==
    /\ phase[a] = "idle"
    /\ IF port[a] = NoPort THEN Free(p) ELSE p = port[a]
    /\ phase' = [phase EXCEPT ![a] = "assigned"]
    /\ port' = [port EXCEPT ![a] = p]
    /\ UNCHANGED <<cmds, fwd, listen, snap, told, wrong>>

\* The app's container starts, and its forwarder with it: first, or as it wakes.
Start(a) ==
    /\ phase[a] \in {"assigned", "stopped"}
    /\ Mode = "eager" \/ told[port[a]] = a
    /\ phase' = [phase EXCEPT ![a] = "running"]
    /\ fwd' = [fwd EXCEPT ![a] = port[a]]
    /\ UNCHANGED <<cmds, port, listen, snap, told, wrong>>

Stop(a) ==
    /\ phase[a] = "running"
    /\ phase' = [phase EXCEPT ![a] = "stopped"]
    /\ fwd' = [fwd EXCEPT ![a] = NoPort]
    /\ UNCHANGED <<cmds, port, listen, snap, told, wrong>>

\* The app is gone for good, or only commands of its revision ever ran: the agent takes its port back.
Release(a) ==
    /\ port[a] /= NoPort
    /\ \/ phase[a] \in {"idle", "stopped"}
       \/ Mode = "early" /\ phase[a] = "running"
    /\ Mode = "uncounted" \/ Its(a) = {}
    /\ phase' = [phase EXCEPT ![a] = IF phase[a] = "running" THEN "leaving" ELSE "idle"]
    /\ port' = [port EXCEPT ![a] = NoPort]
    /\ UNCHANGED <<cmds, fwd, listen, snap, told, wrong>>

\* An early release's forwarder stops after all.
Leave(a) ==
    /\ phase[a] = "leaving"
    /\ phase' = [phase EXCEPT ![a] = "idle"]
    /\ fwd' = [fwd EXCEPT ![a] = NoPort]
    /\ UNCHANGED <<cmds, port, listen, snap, told, wrong>>

\* A command of a's revision is about to run: counted first.
Ask(c, a) ==
    /\ of[c] = NoApp
    /\ of' = [of EXCEPT ![c] = a]
    /\ UNCHANGED <<phase, port, fwd, cmdfwd, listen, snap, told, wrong>>

\* It is given a port where its revision has none.
Give(c, p) ==
    /\ of[c] /= NoApp
    /\ cmdfwd[c] = NoPort
    /\ port[of[c]] = NoPort
    /\ phase[of[c]] = "idle"
    /\ Free(p)
    /\ port' = [port EXCEPT ![of[c]] = p]
    /\ UNCHANGED <<cmds, phase, fwd, listen, snap, told, wrong>>

\* Another program has the port: the command gives it up, and may be given another.
GiveUp(c) ==
    /\ of[c] /= NoApp
    /\ cmdfwd[c] = NoPort
    /\ port[of[c]] /= NoPort
    /\ phase[of[c]] = "idle"
    /\ Mode = "alone" \/ Its(of[c]) = {c}
    /\ port' = [port EXCEPT ![of[c]] = NoPort]
    /\ UNCHANGED <<cmds, phase, fwd, listen, snap, told, wrong>>

StartCommand(c) ==
    /\ of[c] /= NoApp
    /\ cmdfwd[c] = NoPort
    /\ port[of[c]] /= NoPort
    /\ Mode = "hasty" \/ told[port[of[c]]] = of[c]
    /\ cmdfwd' = [cmdfwd EXCEPT ![c] = port[of[c]]]
    /\ UNCHANGED <<phase, port, fwd, of, listen, snap, told, wrong>>

\* The router did not say in time: the command does not start.
FailCommand(c) ==
    /\ of[c] /= NoApp
    /\ cmdfwd[c] = NoPort
    /\ of' = [of EXCEPT ![c] = NoApp]
    /\ UNCHANGED <<phase, port, fwd, cmdfwd, listen, snap, told, wrong>>

\* The command and its forwarder have ended. No longer counted only then.
EndCommand(c) ==
    /\ cmdfwd[c] /= NoPort
    /\ of' = [of EXCEPT ![c] = NoApp]
    /\ cmdfwd' = [cmdfwd EXCEPT ![c] = NoPort]
    /\ UNCHANGED <<phase, port, fwd, listen, snap, told, wrong>>

\* A command calls: what its forwarder sends is taken as its revision's, if the router listens.
CommandCalls(c) ==
    /\ cmdfwd[c] /= NoPort
    /\ listen[cmdfwd[c]] /= NoApp
    /\ wrong' = (wrong \/ listen[cmdfwd[c]] /= of[c])
    /\ UNCHANGED <<cmds, phase, port, fwd, listen, snap, told>>

\* The app calls a peer: its forwarder sends it to its port, and the router takes it there, if it listens.
Call(a) ==
    /\ fwd[a] /= NoPort
    /\ listen[fwd[a]] /= NoApp
    /\ wrong' = (wrong \/ listen[fwd[a]] /= a)
    /\ UNCHANGED <<cmds, phase, port, fwd, listen, snap, told>>

Read ==
    /\ snap = NoApp
    /\ snap' = File
    /\ UNCHANGED <<cmds, phase, port, fwd, listen, told, wrong>>

Apply ==
    /\ snap /= NoApp
    /\ listen' = snap
    /\ snap' = NoApp
    /\ UNCHANGED <<cmds, phase, port, fwd, told, wrong>>

WriteBack ==
    /\ told /= listen
    /\ told' = listen
    /\ UNCHANGED <<cmds, phase, port, fwd, listen, snap, wrong>>

Next ==
    \/ \E a \in Apps, p \in Ports : Assign(a, p)
    \/ \E a \in Apps : Start(a) \/ Stop(a) \/ Release(a) \/ Leave(a) \/ Call(a)
    \/ \E c \in Commands, a \in Apps : Ask(c, a)
    \/ \E c \in Commands, p \in Ports : Give(c, p)
    \/ \E c \in Commands :
        GiveUp(c) \/ StartCommand(c) \/ FailCommand(c) \/ EndCommand(c) \/ CommandCalls(c)
    \/ Read \/ Apply \/ WriteBack

Fairness ==
    /\ WF_vars(Read) /\ WF_vars(Apply) /\ WF_vars(WriteBack)
    /\ \A a \in Apps : WF_vars(Start(a))
    /\ \A c \in Commands : WF_vars(StartCommand(c))

Spec == Init /\ [][Next]_vars /\ Fairness

\* Every call the router takes on a port is the call of the app the port was given to, or of a command of it.
NeverTakenForAnother == ~wrong

\* An app given a port runs in the end: the router listens for it and says so.
GivenAPortRuns == \A a \in Apps : phase[a] = "assigned" ~> phase[a] = "running"

\* A command runs to its end on the port it was started with, whatever else of its revision ends meanwhile.
KeepsItsPort == \A c \in Commands : cmdfwd[c] /= NoPort => port[of[c]] = cmdfwd[c]

\* A command that waits on its revision's port is started in the end, or no longer waits on it.
ACommandsWaitEnds ==
    \A c \in Commands :
        (of[c] /= NoApp /\ port[of[c]] /= NoPort) ~> (cmdfwd[c] /= NoPort \/ of[c] = NoApp \/ port[of[c]] = NoPort)

=============================================================================
