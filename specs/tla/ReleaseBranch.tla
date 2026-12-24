--------------------------- MODULE ReleaseBranch ---------------------------
(***************************************************************************)
(* The branch of a release, opened by several calls of                     *)
(* tools/factory/release.py at once (branch), while somebody opens it by   *)
(* hand: first at the commit to release, and then with the section on top. *)
(* Each call to git is a step of its own, a call may be gone after any of  *)
(* them, its push may land without its hearing so, and anybody may call    *)
(* again.                                                                  *)
(*                                                                         *)
(* A call reads the branch. One with a section it answers with, one        *)
(* without it leaves alone. With none it pushes its own commit, which git  *)
(* does only when there is no such branch at that moment.                  *)
(*                                                                         *)
(* Mode "right" is the script. The naive versions: "follows" pushes as git *)
(* does by itself, which moves a branch that stands at the commit's own    *)
(* parent, "forces" pushes over what is there, and "trusting" answers with *)
(* any branch of that name.                                                *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Callers,
    MaxStops,   \* how many calls are gone midway
    Mode

VARIABLES
    tip,        \* "none", "bare": the commit to release, "hand": somebody's section on it, "else": something else,
                \* or the call whose section it is
    moved,      \* a call changed a branch that was there
    named,      \* what each call's 0 was for, or "none"
    at,         \* where each call is
    stops

vars == <<tip, moved, named, at, stops>>

Sections == Callers \cup {"hand"}

TypeOK ==
    /\ tip \in {"none", "bare", "else"} \cup Sections
    /\ moved \in BOOLEAN
    /\ named \in [Callers -> {"none", "bare", "else"} \cup Sections]
    /\ at \in [Callers -> {"idle", "push", "pushed", "refused", "done"}]
    /\ stops \in 0..MaxStops

Init ==
    /\ tip = "none" /\ moved = FALSE
    /\ named = [c \in Callers |-> "none"]
    /\ at = [c \in Callers |-> "idle"]
    /\ stops = 0

Goes(c, to) == at' = [at EXCEPT ![c] = to]

Reads(c) ==
    /\ at[c] = "idle"
    /\ IF tip = "none" THEN Goes(c, "push") /\ UNCHANGED named
       ELSE IF tip \in Sections \/ Mode = "trusting"
       THEN Goes(c, "done") /\ named' = [named EXCEPT ![c] = tip]
       ELSE Goes(c, "refused") /\ UNCHANGED named
    /\ UNCHANGED <<tip, moved, stops>>

Takes == tip = "none" \/ Mode = "forces" \/ (Mode = "follows" /\ tip = "bare")

Pushes(c) ==
    /\ at[c] = "push"
    /\ IF Takes THEN tip' = c /\ moved' = (moved \/ tip # "none") /\ Goes(c, "pushed")
       ELSE UNCHANGED <<tip, moved>> /\ Goes(c, "refused")
    /\ UNCHANGED <<named, stops>>

Hears(c) ==
    /\ at[c] = "pushed"
    /\ Goes(c, "done")
    /\ named' = [named EXCEPT ![c] = c]
    /\ UNCHANGED <<tip, moved, stops>>

(* The call was refused, and somebody calls again. *)
CallsAgain(c) == at[c] = "refused" /\ Goes(c, "idle") /\ UNCHANGED <<tip, moved, named, stops>>

Stops(c) ==
    /\ at[c] \in {"push", "pushed"}
    /\ stops < MaxStops
    /\ stops' = stops + 1
    /\ Goes(c, "idle")
    /\ UNCHANGED <<tip, moved, named>>

Somebody ==
    /\ \/ tip = "none" /\ tip' \in {"bare", "else"}
       \/ tip = "bare" /\ tip' = "hand"
    /\ UNCHANGED <<moved, named, at, stops>>

Acts(c) == Reads(c) \/ Pushes(c) \/ Hears(c) \/ CallsAgain(c)

Next == Somebody \/ \E c \in Callers: Acts(c) \/ Stops(c)

Spec == Init /\ [][Next]_vars /\ \A c \in Callers: WF_vars(Acts(c))

(* What must never happen. *)
LeftAlone == ~moved
WhatItNamed == \A c \in Callers: named[c] # "none" => named[c] = tip /\ tip \in Sections

(* What must happen in the end: every call names the one section, unless somebody's own branch has none. *)
Opened == <>((\A c \in Callers: named[c] # "none") \/ tip \in {"bare", "else"})
=============================================================================
