----------------------------- MODULE PastaTries -----------------------------
(***************************************************************************)
(* pasta asked again for a network it ended without making                 *)
(* (crates/os/src/pasta.rs, crates/adapters/runc/src/network.rs,           *)
(* crates/adapters/buildah/src/build.rs).                                  *)
(*                                                                         *)
(* A pasta asks the kernel to tell it of each change to the server's       *)
(* neighbours, and then reads the neighbours over the same socket. A       *)
(* change between those two is the first answer it reads: it takes it for  *)
(* a fault and ends. Only once the neighbours are read does it have its    *)
(* child run the command. From then on pasta may end for a reason of its   *)
(* own (a crash).                                                          *)
(*                                                                         *)
(* Mode "changed" is the code: pasta is asked again if it ended for such a *)
(* change. "once": never again (until #2289). "whatever": again for        *)
(* whatever reason it ended.                                               *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Changes,    \* how many times the server's neighbours change
    Mode

VARIABLES
    step,       \* "ask", "started", "told", "made", "ended" (for a change), "crashed" or "given up"
    met,        \* a change came since this pasta asked to be told of them
    left,       \* how many changes are to come
    ran         \* how many times the command was run

vars == <<step, met, left, ran>>

TypeOK ==
    /\ step \in {"ask", "started", "told", "made", "ended", "crashed", "given up"}
    /\ met \in BOOLEAN
    /\ left \in 0..Changes
    /\ ran \in 0..2

Init ==
    /\ step = "ask"
    /\ met = FALSE
    /\ left = Changes
    /\ ran = 0

\* pasta is started, and knows of no change yet.
Start ==
    /\ step = "ask"
    /\ step' = "started"
    /\ met' = FALSE
    /\ UNCHANGED <<left, ran>>

\* It asks to be told of each change.
AskToBeTold ==
    /\ step = "started"
    /\ step' = "told"
    /\ UNCHANGED <<met, left, ran>>

\* A neighbour of the server's comes, goes or is looked for: any program's doing, at any moment.
Change ==
    /\ left > 0
    /\ left' = left - 1
    /\ met' = (met \/ step = "told")
    /\ UNCHANGED <<step, ran>>

\* It reads the neighbours: a change comes first and ends it, or it has its child run the command.
Read ==
    /\ step = "told"
    /\ IF met
       THEN step' = "ended" /\ UNCHANGED ran
       ELSE step' = "made" /\ ran' = ran + 1
    /\ UNCHANGED <<met, left>>

\* pasta ends after the command was run.
Crash ==
    /\ step = "made"
    /\ ran < 2
    /\ step' = "crashed"
    /\ UNCHANGED <<met, left, ran>>

\* What is done about a pasta that ended.
AskAgain ==
    /\ \/ step = "ended" /\ Mode /= "once"
       \/ step = "crashed" /\ Mode = "whatever"
    /\ step' = "ask"
    /\ UNCHANGED <<met, left, ran>>

GiveUp ==
    /\ step = "ended"
    /\ Mode = "once"
    /\ step' = "given up"
    /\ UNCHANGED <<met, left, ran>>

Next == Start \/ AskToBeTold \/ Change \/ Read \/ Crash \/ AskAgain \/ GiveUp

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ WF_vars(Start) /\ WF_vars(AskToBeTold) /\ WF_vars(Read) /\ WF_vars(AskAgain) /\ WF_vars(GiveUp)

\* The command is never run twice.
RunsOnce == ran < 2

\* The network is made in the end, however the changes fall.
MadeInTheEnd == <>(ran > 0)

=============================================================================
