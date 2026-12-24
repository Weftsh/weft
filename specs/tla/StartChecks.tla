---------------------------- MODULE StartChecks ----------------------------
(***************************************************************************)
(* The container each runtime makes and removes as it starts, to be sure   *)
(* it can make any (crates/adapters/runc/src/check.rs). Several runtimes   *)
(* of one server (an agent, a runtime service, one in a machine that has   *)
(* this one's /sys) make their containers' cgroups under one parent, each  *)
(* keeping its bundles and what runc knows in a folder of its own.         *)
(*                                                                         *)
(* A start clears away what earlier starts in its folder left of their     *)
(* checks: first their bundles, then what runc knows of them, with the     *)
(* container and its cgroup. Then it makes a bundle, has `runc run` make   *)
(* the container, waits for its word, and removes it. It can be killed at  *)
(* any step and started again, and the `runc run` it started goes on alone *)
(* (the unit's KillMode is `process`): it reads the bundle's config, makes *)
(* its folder in the state and enters its cgroup, which must hold no       *)
(* process, readies its root in the bundle, writes its state, and runs the *)
(* container. What it cannot do ends it, and it clears up after itself.    *)
(*                                                                         *)
(* Mode "right" is the rule: a name no other start has. The broken ones:   *)
(* "fixed" has one name for every check, as it first was; "per-folder" one *)
(* for every check of a folder; "unswept" clears nothing away; "by-list"   *)
(* clears away only what runc lists, whose state is written; "state-first" *)
(* clears away what runc knows before the bundles.                         *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Runtimes,   \* those that make their cgroups under one parent
    Starts,     \* how often each starts at most: it can be killed at any step of all but the last
    Mode

VARIABLES
    at,         \* where each runtime's start is
    nth,        \* which start of it that is
    runc,       \* where the `runc run` of each start is, and then its container
    bundles,    \* the bundles there are
    dirs,       \* the folders in runc's state
    written,    \* those of them that say what the container is
    groups      \* the cgroups there are

vars == <<at, nth, runc, bundles, dirs, written, groups>>

Checks == {c \in Runtimes \X (1..3) : c[2] <= Starts[c[1]]}

Name(c) ==
    CASE Mode = "fixed" -> <<"check">>
      [] Mode = "per-folder" -> <<c[1]>>
      [] OTHER -> c

\* What a check has in its runtime's own folder, by its name there.
Key(c) == <<c[1], Name(c)>>
Keys == {Key(c) : c \in Checks}
Of(r) == {k \in Keys : k[1] = r}
Now(r) == <<r, nth[r]>>

InCgroup == {"roots", "writes", "runs"}

TypeOK ==
    /\ at \in [Runtimes -> {"down", "sweeps", "sweeps on", "makes", "runs", "waits", "clears", "up", "refused"}]
    /\ nth \in [Runtimes -> 0..3]
    /\ runc \in [Checks -> {"none", "loads", "enters", "ended", "gone", "failed"} \cup InCgroup]
    /\ bundles \subseteq Keys
    /\ written \subseteq dirs
    /\ dirs \subseteq Keys
    /\ groups \subseteq {Name(c) : c \in Checks}

Init ==
    /\ at = [r \in Runtimes |-> "down"]
    /\ nth = [r \in Runtimes |-> 0]
    /\ runc = [c \in Checks |-> "none"]
    /\ bundles = {}
    /\ dirs = {}
    /\ written = {}
    /\ groups = {}

(* The runtime. *)

Start(r) ==
    /\ at[r] = "down"
    /\ nth' = [nth EXCEPT ![r] = @ + 1]
    /\ at' = [at EXCEPT ![r] = IF Mode = "unswept" THEN "makes" ELSE "sweeps"]
    /\ UNCHANGED <<runc, bundles, dirs, written, groups>>

NoBundles(r) ==
    /\ bundles' = bundles \ Of(r)
    /\ UNCHANGED <<runc, dirs, written, groups>>

\* `runc delete --force`: of a state that is written the container and its cgroup too, of any other the folder alone.
NoState(r) ==
    LET theirs == {c \in Checks : Key(c) \in written \cap Of(r) /\ runc[c] \in {"runs", "ended"}} IN
    /\ dirs' = dirs \ (IF Mode = "by-list" THEN written \cap Of(r) ELSE Of(r))
    /\ written' = written \ Of(r)
    /\ runc' = [c \in Checks |-> IF c \in theirs THEN "gone" ELSE runc[c]]
    /\ groups' = groups \ {Name(c) : c \in theirs}
    /\ UNCHANGED bundles

Sweep(r) ==
    /\ at[r] = "sweeps"
    /\ at' = [at EXCEPT ![r] = "sweeps on"]
    /\ CASE Mode = "by-list" -> UNCHANGED <<runc, bundles, dirs, written, groups>>
         [] Mode = "state-first" -> NoState(r)
         [] OTHER -> NoBundles(r)
    /\ UNCHANGED nth

SweepOn(r) ==
    /\ at[r] = "sweeps on"
    /\ at' = [at EXCEPT ![r] = "makes"]
    /\ IF Mode = "state-first" THEN NoBundles(r) ELSE NoState(r)
    /\ UNCHANGED nth

Make(r) ==
    /\ at[r] = "makes"
    /\ at' = [at EXCEPT ![r] = "runs"]
    /\ bundles' = bundles \cup {Key(Now(r))}
    /\ UNCHANGED <<nth, runc, dirs, written, groups>>

Run(r) ==
    /\ at[r] = "runs"
    /\ at' = [at EXCEPT ![r] = "waits"]
    /\ runc' = [runc EXCEPT ![Now(r)] = "loads"]
    /\ UNCHANGED <<nth, bundles, dirs, written, groups>>

\* It heard the word, or that there is no container.
Hear(r) ==
    /\ at[r] = "waits"
    /\ runc[Now(r)] \in {"ended", "gone", "failed"}
    /\ at' = [at EXCEPT ![r] = IF runc[Now(r)] = "ended" THEN "clears" ELSE "refused"]
    /\ UNCHANGED <<nth, runc, bundles, dirs, written, groups>>

Clear(r) ==
    /\ at[r] = "clears"
    /\ at' = [at EXCEPT ![r] = "up"]
    /\ runc' = [runc EXCEPT ![Now(r)] = "gone"]
    /\ bundles' = bundles \ {Key(Now(r))}
    /\ dirs' = dirs \ {Key(Now(r))}
    /\ written' = written \ {Key(Now(r))}
    /\ groups' = groups \ {Name(Now(r))}
    /\ UNCHANGED nth

Kill(r) ==
    /\ at[r] # "down"
    /\ nth[r] < Starts[r]
    /\ at' = [at EXCEPT ![r] = "down"]
    /\ UNCHANGED <<nth, runc, bundles, dirs, written, groups>>

(* `runc run`, which goes on whether or not its runtime does. *)

Load(c) ==
    /\ runc[c] = "loads"
    /\ runc' = [runc EXCEPT ![c] = IF Key(c) \in bundles THEN "enters" ELSE "failed"]
    /\ UNCHANGED <<at, nth, bundles, dirs, written, groups>>

Enter(c) ==
    /\ runc[c] = "enters"
    /\ IF Key(c) \in dirs \/ \E other \in Checks : Name(other) = Name(c) /\ runc[other] \in InCgroup
        THEN runc' = [runc EXCEPT ![c] = "failed"] /\ UNCHANGED <<dirs, groups>>
        ELSE /\ runc' = [runc EXCEPT ![c] = "roots"]
             /\ dirs' = dirs \cup {Key(c)}
             /\ groups' = groups \cup {Name(c)}
    /\ UNCHANGED <<at, nth, bundles, written>>

GiveUp(c) ==
    /\ runc' = [runc EXCEPT ![c] = "failed"]
    /\ dirs' = dirs \ {Key(c)}
    /\ written' = written \ {Key(c)}
    /\ groups' = groups \ {Name(c)}

Root(c) ==
    /\ runc[c] = "roots"
    /\ IF Key(c) \in bundles
        THEN runc' = [runc EXCEPT ![c] = "writes"] /\ UNCHANGED <<dirs, written, groups>>
        ELSE GiveUp(c)
    /\ UNCHANGED <<at, nth, bundles>>

Write(c) ==
    /\ runc[c] = "writes"
    /\ IF Key(c) \in dirs
        THEN /\ runc' = [runc EXCEPT ![c] = "runs"]
             /\ written' = written \cup {Key(c)}
             /\ UNCHANGED <<dirs, groups>>
        ELSE GiveUp(c)
    /\ UNCHANGED <<at, nth, bundles>>

End(c) ==
    /\ runc[c] = "runs"
    /\ runc' = [runc EXCEPT ![c] = "ended"]
    /\ UNCHANGED <<at, nth, bundles, dirs, written, groups>>

Goes ==
    \/ \E r \in Runtimes : Start(r) \/ Sweep(r) \/ SweepOn(r) \/ Make(r) \/ Run(r) \/ Hear(r) \/ Clear(r)
    \/ \E c \in Checks : Load(c) \/ Enter(c) \/ Root(c) \/ Write(c) \/ End(c)

\* Every runtime is up for good, and nothing that was started goes on.
Over ==
    /\ \A r \in Runtimes : at[r] \in {"up", "refused"} /\ nth[r] = Starts[r]
    /\ \A c \in Checks : runc[c] \in {"none", "ended", "gone", "failed"}
    /\ UNCHANGED vars

Next == Goes \/ Over \/ \E r \in Runtimes : Kill(r)

Spec == Init /\ [][Next]_vars /\ WF_vars(Goes)

-----------------------------------------------------------------------------
\* No start is told that it can make no container because of another's.
NeverRefused == \A r \in Runtimes : at[r] # "refused"

\* What a killed start left, whatever it had come to, goes in the end: its bundle, its state, its container, its cgroup.
ClearedAway == <>[](bundles = {} /\ dirs = {} /\ groups = {} /\ \A c \in Checks : runc[c] \notin InCgroup)
=============================================================================
