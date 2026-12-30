----------------------------- MODULE PastaTries -----------------------------
(***************************************************************************)
(* pasta asked again for a network it ended without making                 *)
(* (crates/os/src/pasta.rs, crates/adapters/runc/src/network.rs,           *)
(* crates/adapters/buildah/src/build.rs).                                  *)
(*                                                                         *)
(* A pasta listens on the app's port, starts a child that waits to run the *)
(* command, asks the kernel to tell it of each change to the server's      *)
(* neighbours, and then reads the neighbours over the same socket. A       *)
(* change between those two is the first answer it reads: it takes it for  *)
(* a fault and ends. The child has the port too, and the kernel ends it a  *)
(* moment after its pasta. Only once the neighbours are read does the      *)
(* child run the command. From then on pasta may end for a reason of its   *)
(* own (a crash).                                                          *)
(*                                                                         *)
(* Mode "waits" is the code: pasta is asked again if it ended for such a   *)
(* change, once its child is gone. "once": never again (until #2289).      *)
(* "eager": again at once, whether the child is gone or not. "whatever":   *)
(* again for whatever reason it ended.                                     *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Changes,    \* how many times the server's neighbours change
    Mode

VARIABLES
    step,       \* "ask", "listens", "told", "made", "ended" (for a change), "crashed", "refused" or "given up"
    met,        \* a change came since this pasta asked to be told of them
    child,      \* a child that waits, or was to, still has the port
    left,       \* how many changes are to come
    ran         \* how many times the command was run

vars == <<step, met, child, left, ran>>

TypeOK ==
    /\ step \in {"ask", "listens", "told", "made", "ended", "crashed", "refused", "given up"}
    /\ met \in BOOLEAN
    /\ child \in BOOLEAN
    /\ left \in 0..Changes
    /\ ran \in 0..2

Init ==
    /\ step = "ask"
    /\ met = FALSE
    /\ child = FALSE
    /\ left = Changes
    /\ ran = 0

\* pasta is started: it listens on the port and starts its child, or finds the port taken.
Start ==
    /\ step = "ask"
    /\ IF child
       THEN step' = "refused" /\ UNCHANGED child
       ELSE step' = "listens" /\ child' = TRUE
    /\ met' = FALSE
    /\ UNCHANGED <<left, ran>>

\* It asks to be told of each change.
AskToBeTold ==
    /\ step = "listens"
    /\ step' = "told"
    /\ UNCHANGED <<met, child, left, ran>>

\* A neighbour of the server's comes, goes or is looked for: any program's doing, at any moment.
Change ==
    /\ left > 0
    /\ left' = left - 1
    /\ met' = (met \/ step = "told")
    /\ UNCHANGED <<step, child, ran>>

\* It reads the neighbours: a change comes first and ends it, or it has its child run the command, which lets go of the port.
Read ==
    /\ step = "told"
    /\ IF met
       THEN step' = "ended" /\ UNCHANGED <<child, ran>>
       ELSE step' = "made" /\ child' = FALSE /\ ran' = ran + 1
    /\ UNCHANGED <<met, left>>

\* The kernel ends the child of a pasta that ended.
ChildEnds ==
    /\ child
    /\ step \notin {"listens", "told"}
    /\ child' = FALSE
    /\ UNCHANGED <<step, met, left, ran>>

\* pasta ends after the command was run.
Crash ==
    /\ step = "made"
    /\ ran < 2
    /\ step' = "crashed"
    /\ UNCHANGED <<met, child, left, ran>>

\* What is done about a pasta that ended.
AskAgain ==
    /\ \/ step = "ended" /\ Mode /= "once" /\ (Mode = "eager" \/ ~child)
       \/ step = "crashed" /\ Mode = "whatever"
    /\ step' = "ask"
    /\ UNCHANGED <<met, child, left, ran>>

GiveUp ==
    /\ step = "ended"
    /\ Mode = "once"
    /\ step' = "given up"
    /\ UNCHANGED <<met, child, left, ran>>

Next == Start \/ AskToBeTold \/ Change \/ Read \/ ChildEnds \/ Crash \/ AskAgain \/ GiveUp

Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ WF_vars(Start) /\ WF_vars(AskToBeTold) /\ WF_vars(Read) /\ WF_vars(ChildEnds)
    /\ WF_vars(AskAgain) /\ WF_vars(GiveUp)

\* No pasta finds its port taken by what the one before it left.
NeverRefused == step /= "refused"

\* The command is never run twice.
RunsOnce == ran < 2

\* The network is made in the end, however the changes fall.
MadeInTheEnd == <>(ran > 0)

=============================================================================
