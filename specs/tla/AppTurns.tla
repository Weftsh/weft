------------------------------- MODULE AppTurns -------------------------------
(***************************************************************************)
(* The turns the agent starts and stops apps in (issue #1600;              *)
(* bins/agent/src/turns.rs): what is done to two apps of one server may    *)
(* overlap, what is done to one of them never does.                        *)
(*                                                                         *)
(* A launch, a wake, a freeze, a restart and the disk floor each take the  *)
(* turn of their app alone. The house-keeping looks at every app in one    *)
(* step nobody begins a turn beside, leaves the apps whose turn is taken   *)
(* as they are, and then stops and starts one app after another, each in   *)
(* that app's turn: a stop in a turn the look hands on, a start in a turn  *)
(* taken anew, once it has looked at the app again. A removed preview's    *)
(* build is deleted while nobody has a turn and no house is kept.          *)
(*                                                                         *)
(* An app may never listen: only those in Listening are known to, in time. *)
(*                                                                         *)
(* Mode "each" is the agent. "one": one turn for every app, as before.     *)
(* The others each leave one rule out, said where it is read. What else     *)
(* happens, and what must hold: `AppTurnsClaims.tla`.                      *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Apps,
    Listening,  \* the apps that listen in the end once started
    Ports,
    None,       \* no port
    Crashes,    \* how often an app may crash
    Removed,    \* the apps whose branch may be deleted
    Waiting,    \* whether a visitor and the disk floor wait to be served, for what must happen in the end
    Mode

VARIABLES
    doing,      \* doing[a]: whose turn a's is: "-", "launch", "wake", "restart", "freeze", "floor" or "stop"
    at,         \* at[a]: the step it is at
    own,        \* own[a]: the port that turn has in its hands, or None
    run,        \* run[a]: the port a's process was started on, or None: none runs
    up,         \* up[a]: it listens there
    memory,     \* memory[a]: the port the agent has a listening on, or None
    down,       \* down[a]: the agent leaves a out of the table, as it saw it not running
    record,     \* record[a]: the port in the record of a's snapshot, or None: no record
    image,      \* image[a]: "none", "half" or "whole"
    frozen, stopped, routed, built,     \* what the agent has written down of a, or finds on its disk
    launched,   \* launched[a]: a deploy launched it
    asked,      \* asked[a]: a visitor waits for a, which is frozen
    full,       \* full[a]: the disk floor means to stop a
    table,      \* table[a]: the port the router is told for a, or None
    copy,       \* copy[a]: "copies": the table a's turn is about to write
    house,      \* the house-keeping: "-", "looks" or "starts"
    busy,       \* the apps whose turn was taken when it looked
    seen,       \* the apps it saw run
    planned,    \* the apps it means to start
    crashes,
    wrong       \* a history: what was once done that must never be

vars == <<doing, at, own, run, up, memory, down, record, image, frozen, stopped, routed, built, launched, asked,
          full, table, copy, house, busy, seen, planned, crashes, wrong>>

turn == <<doing, at>>
process == <<run, up>>
known == <<memory, down>>
snapshot == <<record, image>>
said == <<frozen, stopped>>
kept == <<routed, built, launched, asked, full>>
tables == <<table, copy>>
housed == <<house, busy, seen, planned>>
history == <<crashes, wrong>>

TypeOK ==
    /\ doing \in [Apps -> {"-", "launch", "wake", "restart", "freeze", "floor", "stop"}]
    /\ at \in [Apps -> {"-", "claim", "take", "restore", "pick", "start", "listen", "clear", "write", "put",
                        "note", "letgo", "image", "record", "stop"}]
    /\ \A f \in {own, run, memory, record, table} : f \in [Apps -> Ports \cup {None}]
    /\ \A f \in {up, down, frozen, stopped, routed, built, launched, asked, full} : f \in [Apps -> BOOLEAN]
    /\ image \in [Apps -> {"none", "half", "whole"}]
    /\ copy \in [Apps -> [Apps -> Ports \cup {None}]]
    /\ house \in {"-", "looks", "starts"}
    /\ busy \subseteq Apps /\ seen \subseteq Apps /\ planned \subseteq Apps
    /\ crashes \in 0..Crashes
    /\ wrong \subseteq {"port", "restored", "started", "deleted"}

\* Which port it is makes no difference to what happens in the end: there, one stands for all.
AnyOf(s) == IF Waiting /\ s /= {} THEN {CHOOSE x \in s : TRUE} ELSE s

Nothing == [a \in Apps |-> None]
Never == [a \in Apps |-> FALSE]
\* Each app is new (its deploy is about to launch it) or frozen with a snapshot, each on a port of its own.
Init ==
    \E new \in SUBSET Apps, port \in AnyOf({f \in [Apps -> Ports] : \A a, b \in Apps : a /= b => f[a] /= f[b]}) :
        /\ doing = [a \in Apps |-> "-"]
        /\ at = [a \in Apps |-> "-"]
        /\ own = Nothing /\ run = Nothing /\ up = Never /\ memory = Nothing /\ down = Never
        /\ record = [a \in Apps |-> IF a \in new THEN None ELSE port[a]]
        /\ image = [a \in Apps |-> IF a \in new THEN "none" ELSE "whole"]
        /\ frozen = [a \in Apps |-> a \notin new]
        /\ launched = frozen
        /\ stopped = Never /\ asked = Never /\ full = Never
        /\ routed = [a \in Apps |-> TRUE] /\ built = [a \in Apps |-> TRUE]
        /\ table = Nothing /\ copy = [a \in Apps |-> Nothing]
        /\ house = "-" /\ busy = {} /\ seen = {} /\ planned = {}
        /\ crashes = 0 /\ wrong = {}

(***************************************************************************)
(* Turns.                                                                  *)
(***************************************************************************)

\* "begins": a turn begins while the house-keeping looks.
Free(a) ==
    /\ doing[a] = "-"
    /\ house = "looks" => Mode = "begins"
    /\ Mode = "one" => \A b \in Apps : doing[b] = "-"

Begins(a, what, first) ==
    /\ doing' = [doing EXCEPT ![a] = what]
    /\ at' = [at EXCEPT ![a] = first]

Goes(a, next) == at' = [at EXCEPT ![a] = next] /\ UNCHANGED doing

Ends(a) == doing' = [doing EXCEPT ![a] = "-"] /\ at' = [at EXCEPT ![a] = "-"]
(***************************************************************************)
(* Ports. One is picked, and put in the turn's hands, in one step: none an *)
(* app listens on, one a frozen app wakes on, one in another turn's hands, *)
(* or one the table still names; nor one something listens on.             *)
(***************************************************************************)

\* "unclaimed": a start does not say which port it picked; "restores": nor a wake which one it took from a record;
\* "freezes": nor a freeze which one its record is to have.
InHand(b) ==
    CASE Mode = "unclaimed" /\ at[b] \in {"start", "listen"} /\ record[b] = None /\ doing[b] /= "freeze" -> None
      [] Mode = "restores" /\ doing[b] = "wake" -> None
      [] Mode = "freezes" /\ doing[b] = "freeze" -> None
      [] OTHER -> own[b]

\* "letsgo": a port the table still names is given again.
Taken ==
    {memory[b] : b \in Apps} \cup {record[b] : b \in Apps} \cup {InHand(b) : b \in Apps}
        \cup (IF Mode = "letsgo" THEN {} ELSE {table[b] : b \in Apps})
        \cup {run[b] : b \in {c \in Apps : up[c]}}

\* What the router is to be told.
Told == [b \in Apps |-> IF down[b] THEN None ELSE memory[b]]

(***************************************************************************)
(* A start: a launch, a restart, and a wake without a snapshot.            *)
(***************************************************************************)

\* A deploy's, which may be of a revision that runs here already: then three ports may all be taken for a while.
Launch(a) ==
    /\ Free(a) /\ (Waiting => ~launched[a])
    /\ ~frozen[a] /\ ~stopped[a] /\ built[a]
    /\ launched' = [launched EXCEPT ![a] = TRUE]
    /\ Begins(a, "launch", "pick")
    /\ UNCHANGED <<own, process, known, snapshot, said, routed, built, asked, full, tables, housed, history>>

Pick(a) ==
    /\ at[a] = "pick"
    /\ \E p \in AnyOf(Ports \ Taken) : own' = [own EXCEPT ![a] = p]
    /\ Goes(a, "start")
    /\ UNCHANGED <<process, known, snapshot, said, kept, tables, housed, history>>

\* It replaces whatever process of a was there.
Start(a) ==
    /\ at[a] = "start"
    /\ run' = [run EXCEPT ![a] = own[a]]
    /\ up' = [up EXCEPT ![a] = FALSE]
    /\ wrong' = wrong \cup (IF frozen[a] /\ doing[a] = "restart" THEN {"started"} ELSE {})
                      \cup (IF built[a] THEN {} ELSE {"deleted"})
    /\ Goes(a, "listen")
    /\ UNCHANGED <<own, known, snapshot, said, kept, tables, housed, crashes>>

\* The process listens, whether or not the agent has looked yet.
Listens(a) ==
    /\ run[a] /= None /\ ~up[a] /\ at[a] = "listen"
    /\ up' = [up EXCEPT ![a] = TRUE]
    /\ UNCHANGED <<own, turn, run, known, snapshot, said, kept, tables, housed, history>>

\* The agent sees that it listens.
Serves(a) ==
    /\ at[a] = "listen" /\ up[a]
    /\ memory' = [memory EXCEPT ![a] = own[a]]
    /\ down' = [down EXCEPT ![a] = FALSE]
    /\ own' = [own EXCEPT ![a] = None]
    /\ Goes(a, IF doing[a] = "wake" THEN "clear" ELSE "write")
    /\ UNCHANGED <<process, snapshot, said, kept, tables, housed, history>>

\* It ended, or did not listen in time: its start failed.
Fails(a) ==
    /\ at[a] = "listen" /\ ~up[a]
    /\ run' = [run EXCEPT ![a] = None]
    /\ memory' = [memory EXCEPT ![a] = None]
    /\ down' = [down EXCEPT ![a] = FALSE]
    /\ own' = [own EXCEPT ![a] = None]
    /\ asked' = [asked EXCEPT ![a] = FALSE]
    /\ Goes(a, "write")
    /\ UNCHANGED <<up, snapshot, said, routed, built, launched, full, tables, housed, history>>

(***************************************************************************)
(* A wake, from the app's snapshot where it has one.                       *)
(***************************************************************************)

Visit(a) ==
    /\ Waiting
    /\ frozen[a] /\ routed[a] /\ ~asked[a]
    /\ asked' = [asked EXCEPT ![a] = TRUE]
    /\ UNCHANGED <<own, turn, process, known, snapshot, said, routed, built, launched, full, tables, housed, history>>

\* One the floor stopped, or whose build is gone, is not woken: its visitor is told so.
Wake(a) ==
    /\ asked[a] \/ (~Waiting /\ frozen[a])
    /\ Free(a)
    /\ IF frozen[a] /\ ~stopped[a] /\ built[a]
       THEN Begins(a, "wake", IF record[a] = None THEN "pick" ELSE "claim") /\ UNCHANGED asked
       ELSE asked' = [asked EXCEPT ![a] = FALSE] /\ UNCHANGED turn
    /\ UNCHANGED <<own, process, known, snapshot, said, routed, built, launched, full, tables, housed, history>>

\* The record's port is in the wake's hands before the record goes.
Claim(a) ==
    /\ at[a] = "claim"
    /\ own' = [own EXCEPT ![a] = record[a]]
    /\ Goes(a, "take")
    /\ UNCHANGED <<process, known, snapshot, said, kept, tables, housed, history>>

Take(a) ==
    /\ at[a] = "take"
    /\ record' = [record EXCEPT ![a] = None]
    /\ Goes(a, "restore")
    /\ UNCHANGED <<own, process, known, image, said, kept, tables, housed, history>>

Restore(a) ==
    /\ at[a] = "restore"
    /\ run' = [run EXCEPT ![a] = own[a]]
    /\ up' = [up EXCEPT ![a] = FALSE]
    /\ image' = [image EXCEPT ![a] = "none"]
    /\ wrong' = wrong \cup (IF image[a] = "whole" THEN {} ELSE {"restored"})
                      \cup (IF built[a] THEN {} ELSE {"deleted"})
    /\ Goes(a, "listen")
    /\ UNCHANGED <<own, known, record, said, kept, tables, housed, crashes>>

Clear(a) ==
    /\ at[a] = "clear"
    /\ frozen' = [frozen EXCEPT ![a] = FALSE]
    /\ asked' = [asked EXCEPT ![a] = FALSE]
    /\ Goes(a, "write")
    /\ UNCHANGED <<own, process, known, snapshot, stopped, routed, built, launched, full, tables, housed, history>>

(***************************************************************************)
(* A freeze.                                                               *)
(***************************************************************************)

Freeze(a) ==
    /\ Free(a)
    /\ launched[a] /\ ~frozen[a] /\ ~stopped[a] /\ run[a] /= None /\ up[a] /\ memory[a] /= None
    /\ Begins(a, "freeze", "note")
    /\ UNCHANGED <<own, process, known, snapshot, said, kept, tables, housed, history>>

Note(a) ==
    /\ at[a] = "note"
    /\ frozen' = [frozen EXCEPT ![a] = TRUE]
    /\ record' = [record EXCEPT ![a] = None]
    /\ own' = [own EXCEPT ![a] = memory[a]]
    /\ Goes(a, "letgo")
    /\ UNCHANGED <<process, known, image, stopped, kept, tables, housed, history>>

LetGo(a) ==
    /\ at[a] = "letgo"
    /\ memory' = [memory EXCEPT ![a] = None]
    /\ down' = [down EXCEPT ![a] = FALSE]
    /\ image' = [image EXCEPT ![a] = "half"]
    /\ Goes(a, "image")
    /\ UNCHANGED <<own, process, record, said, kept, tables, housed, history>>

\* The checkpoint is whole and the process gone; or it could not be taken, and the process is stopped.
Image(a) ==
    /\ at[a] = "image"
    /\ run' = [run EXCEPT ![a] = None]
    /\ up' = [up EXCEPT ![a] = FALSE]
    /\ \/ /\ image' = [image EXCEPT ![a] = IF @ = "half" THEN "whole" ELSE @]
          /\ Goes(a, "record")
          /\ UNCHANGED own
       \/ /\ image' = [image EXCEPT ![a] = "none"]
          /\ own' = [own EXCEPT ![a] = None]
          /\ Goes(a, "write")
    /\ UNCHANGED <<known, record, said, kept, tables, housed, history>>

Record(a) ==
    /\ at[a] = "record"
    /\ record' = [record EXCEPT ![a] = own[a]]
    /\ own' = [own EXCEPT ![a] = None]
    /\ Goes(a, "write")
    /\ UNCHANGED <<process, known, image, said, kept, tables, housed, history>>

(***************************************************************************)
(* The disk floor, and what the look hands on to be stopped.               *)
(***************************************************************************)

Fills(a) ==
    /\ Waiting /\ a \in Listening
    /\ launched[a] /\ ~stopped[a] /\ ~full[a]
    /\ full' = [full EXCEPT ![a] = TRUE]
    /\ UNCHANGED <<own, turn, process, known, snapshot, said, routed, built, launched, asked, tables,
                   housed, history>>

\* "floor": it stops an app without that app's turn.
Floor(a) ==
    /\ full[a] \/ (~Waiting /\ launched[a] /\ ~stopped[a])
    /\ IF Mode = "floor"
       THEN UNCHANGED turn
       ELSE Free(a) /\ Begins(a, "floor", "write")
    /\ full' = [full EXCEPT ![a] = FALSE]
    /\ stopped' = [stopped EXCEPT ![a] = TRUE]
    /\ run' = [run EXCEPT ![a] = None]
    /\ up' = [up EXCEPT ![a] = FALSE]
    /\ memory' = [memory EXCEPT ![a] = None]
    /\ down' = [down EXCEPT ![a] = FALSE]
    /\ UNCHANGED <<own, snapshot, frozen, routed, built, launched, asked, tables, housed, history>>

Stop(a) ==
    /\ at[a] = "stop"
    /\ run' = [run EXCEPT ![a] = None]
    /\ up' = [up EXCEPT ![a] = FALSE]
    /\ Goes(a, "write")
    /\ UNCHANGED <<own, known, snapshot, said, kept, tables, housed, history>>

(***************************************************************************)
(* The table the router reads, copied from the agent's memory and written  *)
(* in one step. "copies": copied, and written a step later.                *)
(***************************************************************************)

Write(a) ==
    /\ at[a] = "write"
    /\ IF Mode = "copies"
       THEN copy' = [copy EXCEPT ![a] = Told] /\ Goes(a, "put") /\ UNCHANGED table
       ELSE table' = Told /\ Ends(a) /\ UNCHANGED copy
    /\ UNCHANGED <<own, process, known, snapshot, said, kept, housed, history>>

Put(a) ==
    /\ at[a] = "put"
    /\ table' = copy[a]
    /\ copy' = [copy EXCEPT ![a] = Nothing]
    /\ Ends(a)
    /\ UNCHANGED <<own, process, known, snapshot, said, kept, housed, history>>

(***************************************************************************)
(* The house-keeping.                                                      *)
(***************************************************************************)

Look ==
    /\ house = "-"
    /\ Mode = "one" => \A a \in Apps : doing[a] = "-"
    /\ house' = "looks"
    /\ busy' = {a \in Apps : doing[a] /= "-"}
    /\ seen' = {a \in Apps : run[a] /= None}
    /\ UNCHANGED <<own, turn, process, known, snapshot, said, kept, tables, planned, history>>

\* The apps it leaves as they are. "follows": it takes one it did not see for down all the same; "cleans": it removes
\* the image of one that has no record.
LeavesDown(a) == a \in busy /\ Mode /= "follows"
LeavesImage(a) == a \in busy /\ Mode /= "cleans"

Acts ==
    /\ house = "looks"
    /\ LET leaves == IF Mode = "begins" THEN busy \cup {a \in Apps : at[a] \in {"stop"}} ELSE busy
           toStop == {a \in Apps \ leaves : doing[a] = "-" /\ a \in seen /\ (~routed[a] \/ frozen[a] \/ stopped[a])}
           toStart == {a \in Apps \ leaves :
                         a \notin seen /\ routed[a] /\ launched[a] /\ ~frozen[a] /\ ~stopped[a] /\ built[a]}
           memoryThen == [a \in Apps |-> IF a \in toStop THEN None ELSE memory[a]]
           downThen == [a \in Apps |-> IF LeavesDown(a) THEN down[a] ELSE memoryThen[a] /= None /\ a \notin seen]
           recordThen == [a \in Apps |-> IF a \in busy \/ (frozen[a] /\ routed[a]) THEN record[a] ELSE None]
       IN  /\ memory' = memoryThen
           /\ down' = downThen
           /\ record' = recordThen
           /\ image' = [a \in Apps |-> IF LeavesImage(a) \/ recordThen[a] /= None THEN image[a] ELSE "none"]
           /\ frozen' = [a \in Apps |-> frozen[a] /\ (routed[a] \/ a \in busy)]
           /\ table' = [a \in Apps |-> IF downThen[a] THEN None ELSE memoryThen[a]]
           /\ doing' = [a \in Apps |-> IF a \in toStop THEN "stop" ELSE doing[a]]
           /\ at' = [a \in Apps |-> IF a \in toStop THEN "stop" ELSE at[a]]
           /\ planned' = toStart
           /\ house' = IF toStart = {} THEN "-" ELSE "starts"
    /\ busy' = {} /\ seen' = {}
    /\ UNCHANGED <<own, process, stopped, kept, copy, history>>

\* It starts one app after another, and looks at each again in its turn; one whose turn is taken is left for the next
\* look. "blind": it starts what it planned to, whatever happened to it since.
Restart(a) ==
    /\ house = "starts" /\ a \in planned
    /\ \A b \in Apps : doing[b] /= "restart"
    /\ planned' = planned \ {a}
    /\ IF /\ doing[a] = "-"
          /\ Mode = "one" => \A b \in Apps : doing[b] = "-"
          /\ Mode = "blind" \/ (~frozen[a] /\ ~stopped[a] /\ run[a] = None /\ built[a])
       THEN Begins(a, "restart", "pick")
       ELSE UNCHANGED turn
    /\ UNCHANGED <<own, process, known, snapshot, said, kept, tables, house, busy, seen, history>>

HouseKept ==
    /\ house = "starts" /\ planned = {}
    /\ \A b \in Apps : doing[b] /= "restart"
    /\ house' = "-"
    /\ UNCHANGED <<own, turn, process, known, snapshot, said, kept, tables, busy, seen, planned, history>>
===============================================================================
