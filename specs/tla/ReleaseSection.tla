--------------------------- MODULE ReleaseSection ---------------------------
(***************************************************************************)
(* One pull request for a release's section, opened by several calls of    *)
(* tools/factory/release.py at once (by_pull_request). Each call to GitHub *)
(* or git is a step of its own, a call may be gone after any of them, and  *)
(* anybody may call again.                                                 *)
(*                                                                         *)
(* A call reads the pull requests from the branch. With none it reads the  *)
(* branch: one that changes just this it goes on with, any other it leaves *)
(* alone. It pushes, which git refuses when the branch is another by then, *)
(* and then it reads the branch again. It opens the pull request, which    *)
(* GitHub refuses when one is open from the branch, and then it takes that *)
(* one. Last it reads which labels the pull request ever had, and puts     *)
(* needs-qa on one that never had any of the factory's.                    *)
(*                                                                         *)
(* Mode "right" is the script. The naive versions: "forces" pushes over    *)
(* what is there, "trusting" does not look at what the branch changes, and *)
(* "again" does not read which labels there were.                          *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Callers,
    MaxStops,   \* how many calls are gone midway
    Mode

VARIABLES
    branch,     \* "none", "ours": it changes just the section, or "else": somebody's own
    pull,       \* "none", or what the branch changed when its pull request was opened
    label,      \* the factory's: "never", "qa": needs-qa is on, or "moved": an agent moved it on
    lost,       \* somebody's own branch was pushed over
    twice,      \* needs-qa went on after an agent had moved the pull request on
    at,         \* where each caller is
    stops

vars == <<branch, pull, label, lost, twice, at, stops>>

TypeOK ==
    /\ branch \in {"none", "ours", "else"}
    /\ pull \in {"none", "ours", "else"}
    /\ label \in {"never", "qa", "moved"}
    /\ lost \in BOOLEAN /\ twice \in BOOLEAN
    /\ at \in [Callers -> {"idle", "branch", "push", "open", "events", "label", "refused"}]
    /\ stops \in 0..MaxStops

Init ==
    /\ branch = "none" /\ pull = "none" /\ label = "never"
    /\ lost = FALSE /\ twice = FALSE
    /\ at = [c \in Callers |-> "idle"]
    /\ stops = 0

Goes(c, to) == at' = [at EXCEPT ![c] = to]

ReadsPulls(c) ==
    /\ at[c] = "idle"
    /\ Goes(c, IF pull = "none" THEN "branch" ELSE "events")
    /\ UNCHANGED <<branch, pull, label, lost, twice, stops>>

(* Also after a push that was refused. *)
ReadsBranch(c) ==
    /\ at[c] = "branch"
    /\ Goes(c, IF branch = "none" THEN "push"
               ELSE IF branch = "ours" \/ Mode = "trusting" THEN "open" ELSE "refused")
    /\ UNCHANGED <<branch, pull, label, lost, twice, stops>>

Pushes(c) ==
    /\ at[c] = "push"
    /\ IF branch = "none" \/ Mode = "forces"
       THEN branch' = "ours" /\ lost' = (lost \/ branch = "else") /\ Goes(c, "open")
       ELSE UNCHANGED <<branch, lost>> /\ Goes(c, "branch")
    /\ UNCHANGED <<pull, label, twice, stops>>

Opens(c) ==
    /\ at[c] = "open"
    /\ pull' = IF pull = "none" THEN branch ELSE pull
    /\ Goes(c, "events")
    /\ UNCHANGED <<branch, label, lost, twice, stops>>

ReadsEvents(c) ==
    /\ at[c] = "events"
    /\ Goes(c, IF label = "never" \/ Mode = "again" THEN "label" ELSE "idle")
    /\ UNCHANGED <<branch, pull, label, lost, twice, stops>>

Labels(c) ==
    /\ at[c] = "label"
    /\ twice' = (twice \/ label = "moved")
    /\ label' = "qa"
    /\ Goes(c, "idle")
    /\ UNCHANGED <<branch, pull, lost, stops>>

(* The call was refused, and somebody calls again. *)
CallsAgain(c) == at[c] = "refused" /\ Goes(c, "idle") /\ UNCHANGED <<branch, pull, label, lost, twice, stops>>

Stops(c) ==
    /\ at[c] \notin {"idle", "refused"}
    /\ stops < MaxStops
    /\ stops' = stops + 1
    /\ Goes(c, "idle")
    /\ UNCHANGED <<branch, pull, label, lost, twice>>

Somebody ==
    /\ branch = "none"
    /\ branch' = "else"
    /\ UNCHANGED <<pull, label, lost, twice, at, stops>>

(* An agent takes minutes, and a call that read the labels puts its own on a second later. *)
MovesOn ==
    /\ label = "qa"
    /\ \A c \in Callers: at[c] # "label"
    /\ label' = "moved"
    /\ UNCHANGED <<branch, pull, lost, twice, at, stops>>

Acts(c) ==
    \/ ReadsPulls(c) \/ ReadsBranch(c) \/ Pushes(c) \/ Opens(c)
    \/ ReadsEvents(c) \/ Labels(c) \/ CallsAgain(c)

Next == Somebody \/ MovesOn \/ \E c \in Callers: Acts(c) \/ Stops(c)

Spec == Init /\ [][Next]_vars /\ \A c \in Callers: WF_vars(Acts(c))

(* What must never happen. *)
NothingLost == ~lost
OnlyTheSection == pull \in {"none", "ours"}
StartedOnce == ~twice

(* What must happen in the end: the factory has the pull request, unless the branch is somebody's own. *)
HandedOver == <>(label # "never" \/ branch = "else")
=============================================================================
