--------------------------- MODULE PreviewComment ---------------------------
(***************************************************************************)
(* The comment on a pull request that says how its preview stands          *)
(* (decisions 0032 and 0084), and who writes it at once.                   *)
(*                                                                         *)
(* A build, each of a server's two smoke reports and GitHub's own word of  *)
(* a pull request each start a teller, in any control plane, and nothing   *)
(* orders them. A teller reads the newest deployment, and then takes as    *)
(* long as GitHub does to write the comment. GitHub has no write that      *)
(* holds only if the comment is as it was.                                 *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Tellers,
    MaxWrites   \* how often a teller writes at most; 0: until the deployment is as it wrote it

VARIABLES
    kept,       \* the deployment as the control plane keeps it, counted by its changes
    comment,    \* which of those the comment says
    at,         \* where each teller is
    holds,      \* what each teller read last
    writes      \* how often each wrote; counted only where MaxWrites bounds it

vars == <<kept, comment, at, holds, writes>>

Changes == 0..Cardinality(Tellers)

TypeOK ==
    /\ kept \in Changes
    /\ comment \in Changes
    /\ at \in [Tellers -> {"none", "reads", "writes", "looks", "done"}]
    /\ holds \in [Tellers -> Changes]
    /\ writes \in [Tellers -> 0..MaxWrites]

Init ==
    /\ kept = 0
    /\ comment = 0
    /\ at = [t \in Tellers |-> "none"]
    /\ holds = [t \in Tellers |-> 0]
    /\ writes = [t \in Tellers |-> 0]

\* The deployment changes and is told of (a report, a build), or is told of as it is (a pull request pushed to).
Start(t) ==
    /\ at[t] = "none"
    /\ kept' \in {kept, kept + 1}
    /\ at' = [at EXCEPT ![t] = "reads"]
    /\ UNCHANGED <<comment, holds, writes>>

Read(t) ==
    /\ at[t] = "reads"
    /\ holds' = [holds EXCEPT ![t] = kept]
    /\ at' = [at EXCEPT ![t] = "writes"]
    /\ UNCHANGED <<kept, comment, writes>>

\* The moment GitHub has the comment written, however long it was asked before.
Write(t) ==
    /\ at[t] = "writes"
    /\ comment' = holds[t]
    /\ writes' = [writes EXCEPT ![t] = IF MaxWrites = 0 THEN 0 ELSE @ + 1]
    /\ at' = [at EXCEPT ![t] = IF MaxWrites # 0 /\ writes'[t] = MaxWrites THEN "done" ELSE "looks"]
    /\ UNCHANGED <<kept, holds>>

\* It reads the deployment again: as it wrote it, or to be written again.
Look(t) ==
    /\ at[t] = "looks"
    /\ holds' = [holds EXCEPT ![t] = kept]
    /\ at' = [at EXCEPT ![t] = IF holds[t] = kept THEN "done" ELSE "writes"]
    /\ UNCHANGED <<kept, comment, writes>>

Next == \E t \in Tellers : Start(t) \/ Read(t) \/ Write(t) \/ Look(t)

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A t \in Tellers : WF_vars(Read(t)) /\ WF_vars(Write(t)) /\ WF_vars(Look(t))

-----------------------------------------------------------------------------
\* When nobody is at work on it, the comment says the deployment as it is.
SaysTheNewest == (\A t \in Tellers : at[t] \in {"none", "done"}) => comment = kept

\* No teller writes for ever.
EachEnds == \A t \in Tellers : at[t] = "reads" ~> at[t] = "done"
=============================================================================
