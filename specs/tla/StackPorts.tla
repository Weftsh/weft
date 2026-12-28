----------------------------- MODULE StackPorts -----------------------------
(***************************************************************************)
(* Stack ports: how the test stack's start waits for the ports it needs    *)
(* (tools/e2e/up.sh), while what it has just stopped lets go of its own.   *)
(*                                                                         *)
(* It has asked its own tree's programs to end. The control plane first    *)
(* finishes what it holds, or never ends. A stand-in goes within the       *)
(* grace, and is not asked about. Another checkout's program may hold a    *)
(* port too, and may let go of it. up.sh goes round: it reads the clock,   *)
(* asks whether its programs still run, looks at the ports one by one, and *)
(* judges. No port held: it starts. Else, if its programs ran, the grace   *)
(* begins anew, until the limit is over. Once the grace was over it        *)
(* refuses, and else it goes round again. Any time may pass between two    *)
(* steps: a busy machine takes seconds for one.                            *)
(*                                                                         *)
(* Mode "before" is that. "after": it asks about its programs, and reads   *)
(* the clock, once it has looked at the ports (up.sh until #1640).         *)
(* "clock after": it asks first, and reads the clock last.                 *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Grace,      \* how long a held port is waited for once no program of the tree runs
    Limit,      \* how long those programs are waited for
    Mode

VARIABLES
    step,       \* "clock", "ask", "look", "judge", "started" or "refused"
    runs,       \* the tree's program still runs
    held,       \* held[p]: port p is held, by the one it is named after
    grace,      \* what is left of the grace
    left,       \* what is left until the limit
    goes,       \* the time within which the stand-in lets go
    late,       \* the grace was over when the clock was read
    over,       \* the limit was
    ran,        \* the program ran when it was asked about
    looked,     \* the ports looked at in this round
    found,      \* those of them that were held
    overran     \* the program still ran when the limit was over: a history, which up.sh does not have

vars == <<step, runs, held, grace, left, goes, late, over, ran, looked, found, overran>>

Ports == {"program", "stand-in", "other"}

TypeOK ==
    /\ step \in {"clock", "ask", "look", "judge", "started", "refused"}
    /\ held \in [Ports -> BOOLEAN]
    /\ grace \in 0..Grace
    /\ left \in 0..Limit
    /\ goes \in 0..(Grace - 1)
    /\ {runs, late, over, ran, overran} \subseteq BOOLEAN
    /\ found \subseteq looked /\ looked \subseteq Ports

Init ==
    /\ step = "clock"
    /\ held \in [Ports -> BOOLEAN]
    /\ runs \in {r \in BOOLEAN : held["program"] => r}
    /\ grace = Grace
    /\ left = Limit
    /\ goes = Grace - 1
    /\ late = FALSE /\ over = FALSE /\ ran = FALSE /\ overran = FALSE
    /\ looked = {} /\ found = {}

Goes == step \notin {"started", "refused"}

\* Time passes, whatever up.sh is at. The stand-in has let go by the time it is given.
Tick ==
    /\ Goes
    /\ goes > 0 \/ ~held["stand-in"]
    /\ grace' = IF grace > 0 THEN grace - 1 ELSE 0
    /\ left' = IF left > 0 THEN left - 1 ELSE 0
    /\ goes' = IF goes > 0 THEN goes - 1 ELSE 0
    /\ overran' = (overran \/ (left' = 0 /\ runs))
    /\ UNCHANGED <<step, runs, held, late, over, ran, looked, found>>

\* A port is let go of: the program may do so and run on.
LetGo(p) ==
    /\ held[p]
    /\ held' = [held EXCEPT ![p] = FALSE]
    /\ UNCHANGED <<step, runs, grace, left, goes, late, over, ran, looked, found, overran>>

\* The program ends, and holds nothing from then on.
End ==
    /\ runs
    /\ runs' = FALSE
    /\ held' = [held EXCEPT !["program"] = FALSE]
    /\ UNCHANGED <<step, grace, left, goes, late, over, ran, looked, found, overran>>

\* A round begins: `at=$SECONDS`.
Clock ==
    /\ step = "clock"
    /\ step' = "ask"
    /\ late' = (grace = 0)
    /\ over' = (left = 0)
    /\ looked' = {} /\ found' = {}
    /\ UNCHANGED <<runs, held, grace, left, goes, ran, overran>>

\* weft_e2e_programs_run.
Ask ==
    /\ step = "ask"
    /\ step' = "look"
    /\ ran' = runs
    /\ UNCHANGED <<runs, held, grace, left, goes, late, over, looked, found, overran>>

\* weft_e2e_held, which takes each port and lets go of it.
Look(p) ==
    /\ step = "look"
    /\ p \notin looked
    /\ looked' = looked \cup {p}
    /\ found' = IF held[p] THEN found \cup {p} ELSE found
    /\ step' = IF looked' = Ports THEN "judge" ELSE "look"
    /\ UNCHANGED <<runs, held, grace, left, goes, late, over, ran, overran>>

\* What it goes by, which the naive versions find out only now.
Ran == IF Mode = "after" THEN runs ELSE ran
Late == IF Mode = "before" THEN late ELSE grace = 0
Over == IF Mode = "before" THEN over ELSE left = 0

Judge ==
    /\ step = "judge"
    /\ IF found = {}
       THEN step' = "started" /\ UNCHANGED grace
       ELSE IF Ran /\ ~Over
       THEN step' = "clock" /\ grace' = Grace
       ELSE step' = (IF Late THEN "refused" ELSE "clock") /\ UNCHANGED grace
    /\ UNCHANGED <<runs, held, left, goes, late, over, ran, looked, found, overran>>

UpSh == Clock \/ Ask \/ (\E p \in Ports : Look(p)) \/ Judge

Next == UpSh \/ Tick \/ End \/ \E p \in Ports : LetGo(p)

\* The program need not end, nor the other let go.
Spec == Init /\ [][Next]_vars /\ WF_vars(UpSh) /\ WF_vars(Tick) /\ WF_vars(LetGo("stand-in"))

\* It never starts while a port is held.
NeverStartsHeld == step = "started" => \A p \in Ports : ~held[p]

\* What it refuses is another's port, or one of a program of its own that outran the limit.
NeverRefusesItsOwn ==
    step = "refused" =>
        found /= {} /\ "stand-in" \notin found /\ ("program" \in found => overran)

\* It comes to an end, also where the program does not.
Decides == <>(step \in {"started", "refused"})

\* A port that another keeps is refused.
RefusesAnothers == [](held["other"]) => <>(step = "refused")

=============================================================================
