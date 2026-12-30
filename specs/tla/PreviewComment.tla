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
(*                                                                         *)
(* Beside the newest deployment it reads, in the same look, whether an     *)
(* earlier one answers for the branch: a push that was skipped leaves that *)
(* one's address in the comment, or none. The earlier one changes alone    *)
(* too, and who changes it is a teller: a person who asked before the      *)
(* newest was there removes it, or its build, slower than the push that    *)
(* was skipped after it, ends and it starts to answer.                     *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Tellers,
    MaxWrites,  \* how often a teller writes at most; 0: until the deployment is as it wrote it
    LooksAtBoth \* whether who looks again compares the earlier deployment too, or the newest alone

VARIABLES
    kept,       \* what the control plane keeps: the newest deployment, counted by its changes, and whether an earlier answers
    comment,    \* which of those the comment says
    at,         \* where each teller is
    holds,      \* what each teller read last
    writes      \* how often each wrote; counted only where MaxWrites bounds it

vars == <<kept, comment, at, holds, writes>>

Changes == [newest: 0..Cardinality(Tellers), earlier: BOOLEAN]

TypeOK ==
    /\ kept \in Changes
    /\ comment \in Changes
    /\ at \in [Tellers -> {"none", "reads", "writes", "looks", "done"}]
    /\ holds \in [Tellers -> Changes]
    /\ writes \in [Tellers -> 0..MaxWrites]

Init ==
    /\ kept \in [newest: {0}, earlier: BOOLEAN]
    /\ comment = kept
    /\ at = [t \in Tellers |-> "none"]
    /\ holds = [t \in Tellers |-> kept]
    /\ writes = [t \in Tellers |-> 0]

\* The newest deployment changes and is told of (a report, a build, a push after which the one before it is the earlier
\* one), the earlier one is removed or starts to answer, or all is told of as it is (a pull request pushed to).
Start(t) ==
    /\ at[t] = "none"
    /\ kept' \in [newest: {kept.newest, kept.newest + 1}, earlier: BOOLEAN]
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

Same(a, b) == a.newest = b.newest /\ (LooksAtBoth => a.earlier = b.earlier)

\* It reads both again: as it wrote them, or to be written again.
Look(t) ==
    /\ at[t] = "looks"
    /\ holds' = [holds EXCEPT ![t] = kept]
    /\ at' = [at EXCEPT ![t] = IF Same(holds[t], kept) THEN "done" ELSE "writes"]
    /\ UNCHANGED <<kept, comment, writes>>

Next == \E t \in Tellers : Start(t) \/ Read(t) \/ Write(t) \/ Look(t)

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A t \in Tellers : WF_vars(Read(t)) /\ WF_vars(Write(t)) /\ WF_vars(Look(t))

-----------------------------------------------------------------------------
\* When nobody is at work on it, the comment says the deployment as it is, and an address only where one answers.
SaysTheNewest == (\A t \in Tellers : at[t] \in {"none", "done"}) => comment = kept

\* No teller writes for ever.
EachEnds == \A t \in Tellers : at[t] = "reads" ~> at[t] = "done"
=============================================================================
