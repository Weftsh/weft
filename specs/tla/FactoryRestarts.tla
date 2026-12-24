--------------------------- MODULE FactoryRestarts ---------------------------
(***************************************************************************)
(* One pull request at one commit, whose label should start its next       *)
(* agent, while starts are lost or late (tools/factory/restart.py).        *)
(*                                                                         *)
(* Each time the label is put on, one start goes out. It arrives within    *)
(* 45 minutes, unless it slips: then it is lost, or arrives any time       *)
(* later. What arrives claims the item (tools/factory/claim.py): it reads  *)
(* the item and the claim there is, puts on its "eyes", and then looks     *)
(* whether somebody holds a lock on the item, whether the label is on, and *)
(* whether it was put on again since. Any of these: it gives its claim     *)
(* back and stops. So it does when GitHub does not answer one of these     *)
(* looks: its agent is told of an error, and is a start that slipped too.  *)
(* How several claim at once, and a stale claim's removal, are             *)
(* FactoryClaims.tla, so here that removal is one step.                    *)
(*                                                                         *)
(* The script runs on GitHub whenever a CI run ends, by a schedule that    *)
(* comes late or not at all, and by hand, so here at any time, but always  *)
(* one run at a time. When the label has been on for an hour and no claim  *)
(* is newer, it puts on its lock, looks for the lock of another account,   *)
(* reads label and claim again, takes the label off, then its lock, and    *)
(* puts the label on. It may be stopped after any step, and its lock       *)
(* stays. When the label is off and the script is who took it off, its     *)
(* next run goes on from there.                                            *)
(*                                                                         *)
(* The coordinator does the same after 45 minutes, once. It acts on GitHub *)
(* as another account than the script, so GitHub lets both have a lock at  *)
(* once: each looks for the other's after it put on its own.               *)
(*                                                                         *)
(* Mode "right" is what runs. The naive versions: "never" has no scheduled *)
(* run, "forgets" leaves a label off that a stopped run took off, "alone"  *)
(* looks for no lock but its own account's, "unread" does not read again   *)
(* once it has the lock, "blind" claims without a look at the locks,       *)
(* "late" claims without a look at when the label was put on, "keeps"      *)
(* leaves the claim of an agent that was told of an error, and "any" puts  *)
(* back a label whoever took it off.                                       *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    MaxSlips,   \* how many starts are lost or late, or claim and are told of an error
    MaxStops,   \* how often the script is stopped before it is done
    MaxPuts,    \* more than the label is ever put on: TypeOK holds that
    Mode

VARIABLES
    label,      \* whether it is on
    offBy,      \* who took it off: "nobody" while it is on
    puts,       \* how often it was put on
    waited,     \* since then: 0, 1 is 45 minutes, 2 is an hour
    start,      \* start[k]: where the agent is that the k-th time started
    late,       \* the starts that slipped and still arrive
    eyes,       \* whose claim is on the item, or 0
    eyesPut,    \* how often the label had been put on when that claim was made
    slips,
    stops,
    script,     \* where the script is
    coord,      \* where the coordinator is
    locks,      \* who has a lock on the item: "script", "coord"
    lockPut,    \* how often the label had been put on when each made its lock
    coordPut    \* the same, when the coordinator looked

agents == <<start, late, eyes, eyesPut>>
item == <<label, offBy, puts, waited>>
hands == <<script, coord, locks, lockPut, coordPut>>
vars == <<item, agents, slips, stops, hands>>

Starts == 1..MaxPuts
Asking == {"item", "free", "eyed", "unlocked", "there", "undo"}

Init ==
    /\ label = TRUE /\ offBy = "nobody" /\ puts = 1 /\ waited = 0
    /\ start = [k \in Starts |-> IF k = 1 THEN "coming" ELSE "none"]
    /\ late = {} /\ eyes = 0 /\ eyesPut = 0
    /\ slips = 0 /\ stops = 0
    /\ script = "idle" /\ coord = "idle" /\ locks = {} /\ coordPut = 0
    /\ lockPut = [who \in {"script", "coord"} |-> 0]

Claimed == eyes # 0 /\ eyesPut = puts

(* The lock of one that was stopped may be ten minutes old, and then it counts no more. *)
MayPassLock(who) == who \notin locks \/ (who = "script" /\ script = "idle")

(* One made before the label was last put on is no lock of who may put it on again now: that one has read, or will read,
   that it was. *)
Old(who) == lockPut[who] < puts

-----------------------------------------------------------------------------
Goes(k, to) == start' = [start EXCEPT ![k] = to]

Slips(k) ==
    /\ start[k] = "coming" /\ k \notin late /\ slips < MaxSlips
    /\ slips' = slips + 1
    /\ \/ Goes(k, "lost") /\ UNCHANGED late
       \/ late' = late \cup {k} /\ UNCHANGED start
    /\ UNCHANGED <<item, eyes, eyesPut, stops, hands>>

Arrives(k) ==
    /\ start[k] = "coming"
    /\ Goes(k, IF label THEN "item" ELSE "stopped")
    /\ UNCHANGED <<item, late, eyes, eyesPut, slips, stops, hands>>

LooksAtClaim(k) ==
    /\ start[k] = "item"
    /\ Goes(k, IF Claimed THEN "stopped" ELSE "free")
    /\ eyes' = IF Claimed THEN eyes ELSE 0
    /\ UNCHANGED <<item, late, eyesPut, slips, stops, hands>>

Reacts(k) ==
    /\ start[k] = "free"
    /\ IF eyes = 0
       THEN eyes' = k /\ eyesPut' = puts /\ Goes(k, "eyed")
       ELSE Goes(k, "stopped") /\ UNCHANGED <<eyes, eyesPut>>
    /\ UNCHANGED <<item, late, slips, stops, hands>>

LooksForLock(k) ==
    /\ start[k] = "eyed"
    /\ \/ /\ Mode # "blind" /\ \E who \in locks : ~Old(who)
          /\ Goes(k, "undo")
       \/ /\ Mode = "blind" \/ \A who \in {"script", "coord"} : Old(who) \/ MayPassLock(who)
          /\ Goes(k, "unlocked")
    /\ UNCHANGED <<item, late, eyes, eyesPut, slips, stops, hands>>

LooksAtItem(k) ==
    /\ start[k] = "unlocked"
    /\ Goes(k, IF label THEN "there" ELSE "undo")
    /\ UNCHANGED <<item, late, eyes, eyesPut, slips, stops, hands>>

(* Its own claim is older than the label, or another agent removed it as such. *)
LooksWhenPutOn(k) ==
    /\ start[k] = "there"
    /\ Goes(k, IF Mode = "late" \/ (eyes = k /\ eyesPut = puts) THEN "work" ELSE "undo")
    /\ UNCHANGED <<item, late, eyes, eyesPut, slips, stops, hands>>

(* GitHub does not answer the look that is next. *)
GivesUp(k) ==
    /\ start[k] \in {"eyed", "unlocked", "there"} /\ slips < MaxSlips
    /\ slips' = slips + 1
    /\ Goes(k, IF Mode = "keeps" THEN "stopped" ELSE "undo")
    /\ UNCHANGED <<item, late, eyes, eyesPut, stops, hands>>

GivesBack(k) ==
    /\ start[k] = "undo"
    /\ eyes' = IF eyes = k THEN 0 ELSE eyes
    /\ Goes(k, "stopped")
    /\ UNCHANGED <<item, late, eyesPut, slips, stops, hands>>

(* It moves the item on, as the last thing it does. *)
Finishes(k) ==
    /\ start[k] = "work" /\ label
    /\ label' = FALSE /\ offBy' = "agent"
    /\ Goes(k, "done")
    /\ UNCHANGED <<puts, waited, late, eyes, eyesPut, slips, stops, hands>>

AgentSteps(k) ==
    \/ Arrives(k) \/ LooksAtClaim(k) \/ Reacts(k) \/ LooksForLock(k)
    \/ LooksAtItem(k) \/ LooksWhenPutOn(k) \/ GivesBack(k)

(* A start that does not slip has arrived, and asked, before 45 minutes are over. Nor does a run of the script (its job
   is ended after 5) or a move of the coordinator (its lock lasts 10) take as long. *)
TimePasses ==
    /\ label /\ waited < 2 /\ script = "idle" /\ coord \in {"idle", "done"}
    /\ \A k \in Starts : start[k] \in {"coming"} \cup Asking => k \in late
    /\ waited' = waited + 1
    /\ UNCHANGED <<label, offBy, puts, agents, slips, stops, hands>>

-----------------------------------------------------------------------------
PutOn ==
    /\ label' = TRUE /\ offBy' = "nobody" /\ puts' = puts + 1 /\ waited' = 0
    /\ start' = [start EXCEPT ![puts + 1] = "coming"]
    /\ UNCHANGED <<late, eyes, eyesPut>>

ScriptGoes(to) == script' = to
Same == UNCHANGED <<agents, slips, stops, coord, coordPut>>

ScriptLooks ==
    /\ script = "idle" /\ Mode # "never"
    /\ \/ label /\ waited = 2 /\ ~Claimed /\ ScriptGoes("due")
       \* Only one run at a time, so whatever lock it finds of its own is a stopped run's: it removes that first.
       \/ ~label /\ ((offBy = "script" /\ Mode # "forgets") \/ (offBy = "agent" /\ Mode = "any")) /\ ScriptGoes("off")
    /\ UNCHANGED <<item, locks, lockPut>> /\ Same

ScriptLocks ==
    /\ script = "due"
    /\ locks' = locks \cup {"script"} /\ lockPut' = [lockPut EXCEPT !["script"] = puts]
    /\ ScriptGoes("locked")
    /\ UNCHANGED item /\ Same

ScriptLooksForLock ==
    /\ script = "locked"
    /\ ScriptGoes(IF Mode # "alone" /\ "coord" \in locks THEN "undo" ELSE IF Mode = "unread" THEN "holds" ELSE "clear")
    /\ UNCHANGED <<item, locks, lockPut>> /\ Same

(* The label first: were it read last, it could be back on since the look at when that was. *)
ScriptLooksAgain ==
    /\ \/ script = "clear" /\ ScriptGoes(IF label THEN "on" ELSE "undo")
       \/ script = "on" /\ ScriptGoes(IF waited = 2 /\ ~Claimed THEN "holds" ELSE "undo")
    /\ UNCHANGED <<item, locks, lockPut>> /\ Same

ScriptTakesOff ==
    /\ script = "holds"
    /\ IF label
       THEN label' = FALSE /\ offBy' = "script" /\ ScriptGoes("off")
       ELSE ScriptGoes("undo") /\ UNCHANGED <<label, offBy>>
    /\ UNCHANGED <<puts, waited, locks, lockPut>> /\ Same

(* Before the label goes on: the agent it starts must not find the item locked. *)
ScriptUnlocks ==
    /\ script \in {"off", "undo"}
    /\ locks' = locks \ {"script"}
    /\ ScriptGoes(IF script = "off" THEN "adds" ELSE "idle")
    /\ UNCHANGED <<item, lockPut>> /\ Same

ScriptPutsOn ==
    /\ script = "adds"
    /\ PutOn
    /\ ScriptGoes("idle")
    /\ UNCHANGED <<slips, stops, coord, coordPut, locks, lockPut>>

ScriptStops ==
    /\ script # "idle" /\ stops < MaxStops
    /\ stops' = stops + 1
    /\ ScriptGoes("idle")
    /\ UNCHANGED <<item, agents, slips, coord, coordPut, locks, lockPut>>

ScriptSteps ==
    \/ ScriptLooks \/ ScriptLocks \/ ScriptLooksForLock \/ ScriptLooksAgain
    \/ ScriptTakesOff \/ ScriptUnlocks \/ ScriptPutsOn

-----------------------------------------------------------------------------
CoordGoes(to) == coord' = to
Alike == UNCHANGED <<agents, slips, stops, script>>

CoordLooks ==
    /\ coord = "idle" /\ label /\ waited >= 1 /\ ~Claimed
    /\ CoordGoes("due") /\ coordPut' = puts
    /\ UNCHANGED <<item, locks, lockPut>> /\ Alike

CoordLocks ==
    /\ coord = "due"
    /\ locks' = locks \cup {"coord"} /\ lockPut' = [lockPut EXCEPT !["coord"] = puts]
    /\ CoordGoes("locked")
    /\ UNCHANGED <<item, coordPut>> /\ Alike

CoordLooksForLock ==
    /\ coord = "locked"
    /\ \/ Mode # "alone" /\ "script" \in locks /\ CoordGoes("undo")
       \/ Mode = "alone" /\ CoordGoes("clear")
       \/ MayPassLock("script") /\ CoordGoes(IF Mode = "unread" THEN "holds" ELSE "clear")
    /\ UNCHANGED <<item, locks, lockPut, coordPut>> /\ Alike

(* It locks within ten minutes of its look, and refuses when the label or a claim was put on in the last ten: either
   came after that look. *)
CoordLooksAgain ==
    /\ \/ coord = "clear" /\ CoordGoes(IF label THEN "on" ELSE "undo")
       \/ coord = "on" /\ CoordGoes(IF puts = coordPut /\ ~Claimed THEN "holds" ELSE "undo")
    /\ UNCHANGED <<item, locks, lockPut, coordPut>> /\ Alike

CoordTakesOff ==
    /\ coord = "holds"
    /\ IF label
       THEN label' = FALSE /\ offBy' = "coord" /\ CoordGoes("off")
       ELSE CoordGoes("undo") /\ UNCHANGED <<label, offBy>>
    /\ UNCHANGED <<puts, waited, locks, lockPut, coordPut>> /\ Alike

CoordUnlocks ==
    /\ coord \in {"off", "undo"}
    /\ locks' = locks \ {"coord"}
    /\ CoordGoes(IF coord = "off" THEN "adds" ELSE "done")
    /\ UNCHANGED <<item, lockPut, coordPut>> /\ Alike

CoordPutsOn ==
    /\ coord = "adds"
    /\ PutOn
    /\ CoordGoes("done")
    /\ UNCHANGED <<slips, stops, script, locks, lockPut, coordPut>>

CoordSteps ==
    \/ CoordLooks \/ CoordLocks \/ CoordLooksForLock \/ CoordLooksAgain
    \/ CoordTakesOff \/ CoordUnlocks \/ CoordPutsOn

-----------------------------------------------------------------------------
Next ==
    \/ \E k \in Starts : AgentSteps(k) \/ Slips(k) \/ GivesUp(k) \/ Finishes(k)
    \/ TimePasses
    \/ ScriptSteps \/ ScriptStops
    \/ CoordSteps

(* Nothing makes a start slip or stops the script, and the coordinator need never look: its once may have been before. *)
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(TimePasses) /\ WF_vars(ScriptSteps)
    /\ WF_vars(CoordSteps /\ coord # "idle")
    /\ \A k \in Starts : WF_vars(AgentSteps(k))

-----------------------------------------------------------------------------
TypeOK ==
    /\ label \in BOOLEAN /\ (label <=> offBy = "nobody")
    /\ puts \in 1..(MaxPuts - 1) /\ waited \in 0..2
    /\ start \in [Starts -> {"none", "coming", "lost", "stopped", "work", "done"} \cup Asking]
    /\ eyes \in 0..puts /\ eyesPut \in 0..puts
    /\ locks \subseteq {"script", "coord"} /\ \A who \in locks : lockPut[who] \in 1..puts
    /\ script \in {"idle", "due", "locked", "clear", "on", "holds", "off", "undo", "adds"}
    /\ coord \in {"idle", "due", "locked", "clear", "on", "holds", "off", "undo", "adds", "done"}

(* Never two agents at work on the commit: also not one that comes late, while the label is being put on again. *)
OneAtWork == Cardinality({k \in Starts : start[k] \in {"work", "done"}}) <= 1

(* Script and coordinator never both act on one lost start: whoever takes the label off, it was on for 45 minutes. *)
OncePerLostStart == [][(label /\ offBy' \in {"script", "coord"}) => waited >= 1]_vars

(* What an agent took off stays off. *)
NotPutBack == [][offBy = "agent" => ~label']_vars

(* Whatever slipped or was stopped, an agent has the pull request in the end. *)
StartedInTheEnd == <>(\E k \in Starts : start[k] \in {"work", "done"})
=============================================================================
