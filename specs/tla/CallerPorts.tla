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
(* Mode "careful": the agent starts an app's forwarder only once the       *)
(* router has written back that it listens on the app's port for it, and   *)
(* takes a port back only once the app's forwarder has stopped. "early":   *)
(* it takes the port back while the forwarder still runs. "eager": it      *)
(* starts the forwarder without waiting for the router's word.             *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Apps,
    Ports,
    NoApp,
    NoPort,
    Mode

VARIABLES
    phase,      \* phase[a]: "idle", "assigned", "running", "stopped", "leaving" (port taken back, forwarder still up)
    port,       \* port[a]: the port the agent's file gives app a, or NoPort
    fwd,        \* fwd[a]: the port app a's forwarder sends to, or NoPort while it is not running
    listen,     \* listen[p]: the app the router takes a call on port p to be from, or NoApp (not listening)
    snap,       \* the agent's file as the router last read it and has not yet applied, or NoApp
    told,       \* told[p]: what the router last wrote back about port p
    wrong       \* a call was taken for another app's

vars == <<phase, port, fwd, listen, snap, told, wrong>>

File == [p \in Ports |-> IF \E a \in Apps : port[a] = p THEN CHOOSE a \in Apps : port[a] = p ELSE NoApp]

TypeOK ==
    /\ phase \in [Apps -> {"idle", "assigned", "running", "stopped", "leaving"}]
    /\ port \in [Apps -> Ports \cup {NoPort}]
    /\ fwd \in [Apps -> Ports \cup {NoPort}]
    /\ listen \in [Ports -> Apps \cup {NoApp}]
    /\ snap \in [Ports -> Apps \cup {NoApp}] \cup {NoApp}
    /\ told \in [Ports -> Apps \cup {NoApp}]
    /\ wrong \in BOOLEAN

Init ==
    /\ phase = [a \in Apps |-> "idle"]
    /\ port = [a \in Apps |-> NoPort]
    /\ fwd = [a \in Apps |-> NoPort]
    /\ listen = [p \in Ports |-> NoApp]
    /\ snap = NoApp
    /\ told = [p \in Ports |-> NoApp]
    /\ wrong = FALSE

\* The agent gives an app a port no app of its file holds.
Assign(a, p) ==
    /\ phase[a] = "idle"
    /\ \A b \in Apps : port[b] /= p
    /\ phase' = [phase EXCEPT ![a] = "assigned"]
    /\ port' = [port EXCEPT ![a] = p]
    /\ UNCHANGED <<fwd, listen, snap, told, wrong>>

\* The app's container starts, and its forwarder with it: first, or as it wakes.
Start(a) ==
    /\ phase[a] \in {"assigned", "stopped"}
    /\ Mode = "eager" \/ told[port[a]] = a
    /\ phase' = [phase EXCEPT ![a] = "running"]
    /\ fwd' = [fwd EXCEPT ![a] = port[a]]
    /\ UNCHANGED <<port, listen, snap, told, wrong>>

Stop(a) ==
    /\ phase[a] = "running"
    /\ phase' = [phase EXCEPT ![a] = "stopped"]
    /\ fwd' = [fwd EXCEPT ![a] = NoPort]
    /\ UNCHANGED <<port, listen, snap, told, wrong>>

\* The app is gone for good: the agent takes its port back.
Release(a) ==
    /\ \/ phase[a] = "stopped"
       \/ Mode = "early" /\ phase[a] = "running"
    /\ phase' = [phase EXCEPT ![a] = IF phase[a] = "running" THEN "leaving" ELSE "idle"]
    /\ port' = [port EXCEPT ![a] = NoPort]
    /\ UNCHANGED <<fwd, listen, snap, told, wrong>>

\* An early release's forwarder stops after all.
Leave(a) ==
    /\ phase[a] = "leaving"
    /\ phase' = [phase EXCEPT ![a] = "idle"]
    /\ fwd' = [fwd EXCEPT ![a] = NoPort]
    /\ UNCHANGED <<port, listen, snap, told, wrong>>

\* The app calls a peer: its forwarder sends it to its port, and the router takes it there, if it listens.
Call(a) ==
    /\ fwd[a] /= NoPort
    /\ listen[fwd[a]] /= NoApp
    /\ wrong' = (wrong \/ listen[fwd[a]] /= a)
    /\ UNCHANGED <<phase, port, fwd, listen, snap, told>>

Read ==
    /\ snap = NoApp
    /\ snap' = File
    /\ UNCHANGED <<phase, port, fwd, listen, told, wrong>>

Apply ==
    /\ snap /= NoApp
    /\ listen' = snap
    /\ snap' = NoApp
    /\ UNCHANGED <<phase, port, fwd, told, wrong>>

WriteBack ==
    /\ told /= listen
    /\ told' = listen
    /\ UNCHANGED <<phase, port, fwd, listen, snap, wrong>>

Next ==
    \/ \E a \in Apps, p \in Ports : Assign(a, p)
    \/ \E a \in Apps : Start(a) \/ Stop(a) \/ Release(a) \/ Leave(a) \/ Call(a)
    \/ Read \/ Apply \/ WriteBack

Fairness ==
    /\ WF_vars(Read) /\ WF_vars(Apply) /\ WF_vars(WriteBack)
    /\ \A a \in Apps : WF_vars(Start(a))

Spec == Init /\ [][Next]_vars /\ Fairness

\* Every call the router takes on a port is the call of the app the port was given to.
NeverTakenForAnother == ~wrong

\* An app given a port runs in the end: the router listens for it and says so.
GivenAPortRuns == \A a \in Apps : phase[a] = "assigned" ~> phase[a] = "running"

=============================================================================
