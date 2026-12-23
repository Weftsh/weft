------------------------------ MODULE LiveLook ------------------------------
(***************************************************************************)
(* Live looks at the site a deploy put live (.github/workflows/live.yml),  *)
(* while others push to main and their deploys go out.                     *)
(*                                                                         *)
(* Commits are numbered in the order of their pushes. CI passes or fails   *)
(* each. A Deploy run starts for one that passed, one run at a time. It    *)
(* finds the build first, and lets go when a newer push took the build     *)
(* over; else it switches the site, and then succeeds, or fails and puts   *)
(* the commit before back. A run that succeeded or let go is green to      *)
(* GitHub, and starts a look some time later.                              *)
(*                                                                         *)
(* A look holds the pages against what one commit says of them. It fails   *)
(* when that commit's own pages are broken, or when the site was another   *)
(* commit's at any moment of the look. Only then does it ask for the       *)
(* newer Deploy runs, and leaves the answer to one that is under way or    *)
(* had its hands on the site.                                              *)
(*                                                                         *)
(* Mode "right" is the workflow. The others: "main" looks with the newest  *)
(* commit of main, as it did; "always" also looks for a run that let go;   *)
(* "fails" counts every look that fails; "succeeded" leaves the answer to  *)
(* a newer run under way or that succeeded, not to one that put the site   *)
(* back; "cancels" has each look that starts end the one that runs.        *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Commits,    \* how many commits main gets at most
    Mode

VARIABLES
    pushed,     \* the newest commit of main
    broken,     \* the commits whose own pages are not as they say
    ci,         \* of each commit: "no", "passed" or "failed"
    deploy,     \* of each commit: "no", "finds", "switched", "live", "back" or "let go"
    site,       \* the commit whose pages are served, 0 the one from before
    before,     \* the one served before the last switch
    look,       \* of each commit's deploy: "no", "looks", "looked", "green", "red", "left" or "cancelled"
    with,       \* the commit each look checked out
    other       \* the looks that met pages of another commit than theirs

vars == <<pushed, broken, ci, deploy, site, before, look, with, other>>

All == 1..Commits
UnderWay(c) == deploy[c] \in {"finds", "switched"}

TypeOK ==
    /\ pushed \in 0..Commits
    /\ broken \subseteq All
    /\ ci \in [All -> {"no", "passed", "failed"}]
    /\ deploy \in [All -> {"no", "finds", "switched", "live", "back", "let go"}]
    /\ site \in 0..Commits
    /\ before \in 0..Commits
    /\ look \in [All -> {"no", "looks", "looked", "green", "red", "left", "cancelled"}]
    /\ with \in [All -> 0..Commits]
    /\ other \subseteq All

Init ==
    /\ pushed = 0
    /\ broken \in SUBSET All
    /\ ci = [c \in All |-> "no"]
    /\ deploy = [c \in All |-> "no"]
    /\ site = 0
    /\ before = 0
    /\ look = [c \in All |-> "no"]
    /\ with = [c \in All |-> 0]
    /\ other = {}

Push ==
    /\ pushed < Commits
    /\ pushed' = pushed + 1
    /\ UNCHANGED <<broken, ci, deploy, site, before, look, with, other>>

Check(c) ==
    /\ c <= pushed
    /\ ci[c] = "no"
    /\ \E end \in {"passed", "failed"}: ci' = [ci EXCEPT ![c] = end]
    /\ UNCHANGED <<pushed, broken, deploy, site, before, look, with, other>>

(* One at a time (deploy.yml's concurrency), and never an older commit than one before it (not-older.sh). *)
Find(c) ==
    /\ ci[c] = "passed"
    /\ deploy[c] = "no"
    /\ \A d \in All: ~UnderWay(d) /\ (d > c => deploy[d] = "no") /\ (d < c => ci[d] # "no")
    /\ \A d \in All: d < c /\ ci[d] = "passed" => deploy[d] # "no"
    /\ deploy' = [deploy EXCEPT ![c] = "finds"]
    /\ UNCHANGED <<pushed, broken, ci, site, before, look, with, other>>

LetGo(c) ==
    /\ deploy[c] = "finds"
    /\ c < pushed
    /\ deploy' = [deploy EXCEPT ![c] = "let go"]
    /\ UNCHANGED <<pushed, broken, ci, site, before, look, with, other>>

(* Every look under way meets the new pages, and so does one whose time to look has not ended. *)
Serve(c) ==
    /\ site' = c
    /\ other' = other \cup {l \in All: look[l] = "looks" /\ with[l] # c}

Switch(c) ==
    /\ deploy[c] = "finds"
    /\ deploy' = [deploy EXCEPT ![c] = "switched"]
    /\ before' = site
    /\ Serve(c)
    /\ UNCHANGED <<pushed, broken, ci, look, with>>

Succeed(c) ==
    /\ deploy[c] = "switched"
    /\ deploy' = [deploy EXCEPT ![c] = "live"]
    /\ UNCHANGED <<pushed, broken, ci, site, before, look, with, other>>

PutBack(c) ==
    /\ deploy[c] = "switched"
    /\ deploy' = [deploy EXCEPT ![c] = "back"]
    /\ Serve(before)
    /\ UNCHANGED <<pushed, broken, ci, before, look, with>>

Start(c) ==
    /\ look[c] = "no"
    /\ deploy[c] = "live" \/ (Mode = "always" /\ deploy[c] = "let go")
    /\ with' = [with EXCEPT ![c] = IF Mode = "main" THEN pushed ELSE c]
    /\ look' = [l \in All |->
        IF l = c THEN "looks"
        ELSE IF Mode = "cancels" /\ look[l] \in {"looks", "looked"} THEN "cancelled"
        ELSE look[l]]
    /\ other' = IF site # with'[c] THEN other \cup {c} ELSE other
    /\ UNCHANGED <<pushed, broken, ci, deploy, site, before>>

Fails(c) == with[c] \in broken \/ c \in other

Looked(c) ==
    /\ look[c] = "looks"
    /\ look' = [look EXCEPT ![c] = IF Fails(c) THEN "looked" ELSE "green"]
    /\ UNCHANGED <<pushed, broken, ci, deploy, site, before, with, other>>

(* Whether a newer run may have had other pages served while this one looked. *)
Newer(c) ==
    \E d \in All:
        /\ d > c
        /\ Mode # "fails"
        /\ UnderWay(d) \/ deploy[d] = "live" \/ (Mode # "succeeded" /\ deploy[d] = "back")

Judge(c) ==
    /\ look[c] = "looked"
    /\ look' = [look EXCEPT ![c] = IF Newer(c) THEN "left" ELSE "red"]
    /\ UNCHANGED <<pushed, broken, ci, deploy, site, before, with, other>>

Goes(c) ==
    \/ Check(c) \/ Find(c) \/ LetGo(c) \/ Switch(c) \/ Succeed(c) \/ PutBack(c)
    \/ Start(c) \/ Looked(c) \/ Judge(c)

Next == Push \/ \E c \in All: Goes(c)

(* A push may come or not. What was started ends. *)
Spec == Init /\ [][Next]_vars /\ \A c \in All: WF_vars(Goes(c))

(* What must never happen: a red look over pages that are as their commit says. *)
RedMeansBroken == \A c \in All: look[c] = "red" => c \in broken /\ deploy[c] = "live"

(* What must happen in the end: broken pages that stay turn a run on main red, their look or the CI or Deploy run of a  *)
(* commit after them, which is fixed first and whose deploy is looked at.                                              *)
Told ==
    \/ site \notin broken
    \/ look[site] = "red"
    \/ \E c \in All: c > site /\ (ci[c] = "failed" \/ deploy[c] = "back")
BrokenIsTold == <>[]Told
=============================================================================
