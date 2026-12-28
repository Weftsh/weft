---------------------------- MODULE HeldRevision ----------------------------
(***************************************************************************)
(* Held revision: what a server serves of a routing table read while a pass*)
(* over its apps is under way (bins/agent/src/table.rs, not_yet.rs,        *)
(* building.rs; decision 0043).                                            *)
(*                                                                         *)
(* A pass reads the table on disk, stops what it does not name, and starts *)
(* what it does, one app after another. It waits for each to listen, so for*)
(* as long as the slowest takes. The claim loop makes passes and so does the*)
(* loop that keeps house, one at a time. Beside them the table is read every*)
(* two seconds. A table says who may ask, which the router alone acts on,  *)
(* and which revision of an app is served, which has to run first.         *)
(*                                                                         *)
(* Mode "held": a read writes who may ask at once. While a pass is under way*)
(* it leaves the app on the revision that answers where the one named does *)
(* not, and whoever makes the next pass first writes the table whole.      *)
(* "whole": every read writes all of it, as the loop beside all else did at*)
(* first. "waits": nothing is written while a pass is under way. "forgets":*)
(* what was left out is written by the next read of a newer table alone.   *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Mode,
    Revisions,  \* the app's, each with its build here
    Changes,    \* how often the control plane's table changes
    Crashes     \* how often a revision that runs ends by itself

Makers == {"claims", "house"}
Tables == [rev : Revisions, who : 0..Changes]

VARIABLES
    asked,      \* the control plane's table: the revision it names, and who may ask
    heard,      \* the last one this server read
    disk,       \* what the router goes by
    inPart,     \* something of `heard` was left out of `disk`
    up,         \* the revisions that answer
    pass,       \* who makes the pass under way, "none" without one
    goesBy,     \* the revision that pass read
    ready,      \* the makers that wrote the table for the pass they are about to make
    changes, crashes

vars == <<asked, heard, disk, inPart, up, pass, goesBy, ready, changes, crashes>>

TypeOK ==
    /\ asked \in Tables /\ heard \in Tables /\ disk \in Tables
    /\ inPart \in BOOLEAN
    /\ up \subseteq Revisions
    /\ pass \in Makers \cup {"none"}
    /\ goesBy \in Revisions
    /\ ready \subseteq Makers
    /\ changes \in 0..Changes
    /\ crashes \in 0..Crashes

Init ==
    /\ \E r \in Revisions :
        /\ asked = [rev |-> r, who |-> 0]
        /\ up = {r}
        /\ goesBy = r
    /\ heard = asked /\ disk = asked
    /\ inPart = FALSE
    /\ pass = "none"
    /\ ready = {}
    /\ changes = 0 /\ crashes = 0

\* A deploy, a promotion or a rollback, or a change of who may ask, or both.
Change ==
    /\ changes < Changes
    /\ changes' = changes + 1
    /\ \E r \in Revisions, who \in {asked.who, changes'} : asked' = [rev |-> r, who |-> who]
    /\ UNCHANGED <<heard, disk, inPart, up, pass, goesBy, ready, crashes>>

\* The table is read, by whichever loop, and written as far as it is served now.
Read ==
    /\ heard /= asked
    /\ heard' = asked
    /\ LET busy == pass /= "none"
           keeps == Mode /= "whole" /\ busy /\ disk.rev \in up /\ asked.rev \notin up
       IN  /\ disk' = IF Mode = "waits" /\ busy THEN disk
                      ELSE [asked EXCEPT !.rev = IF keeps THEN disk.rev ELSE @]
           /\ inPart' = (Mode /= "whole" /\ busy)
    /\ UNCHANGED <<asked, up, pass, goesBy, ready, changes, crashes>>

\* Between two passes, whoever makes the next one writes the table whole.
WritesWhole(m) ==
    /\ pass = "none" /\ m \notin ready
    /\ ready' = ready \cup {m}
    /\ IF inPart /\ Mode /= "forgets"
       THEN disk' = heard /\ inPart' = FALSE
       ELSE UNCHANGED <<disk, inPart>>
    /\ UNCHANGED <<asked, heard, up, pass, goesBy, changes, crashes>>

\* The other may have begun one since: the claim loop then waits for its turn, and the loop that keeps house looks
\* again later.
LooksLater ==
    /\ pass = "claims" /\ "house" \in ready
    /\ ready' = ready \ {"house"}
    /\ UNCHANGED <<asked, heard, disk, inPart, up, pass, goesBy, changes, crashes>>

\* It reads the table on disk, and stops what that does not name.
Begins(m) ==
    /\ pass = "none" /\ m \in ready
    /\ pass' = m
    /\ ready' = ready \ {m}
    /\ goesBy' = disk.rev
    /\ up' = up \cap {disk.rev}
    /\ UNCHANGED <<asked, heard, disk, inPart, changes, crashes>>

\* The app's own turn, before or after another app is waited for.
Starts ==
    /\ pass /= "none" /\ goesBy \notin up
    /\ up' = up \cup {goesBy}
    /\ UNCHANGED <<asked, heard, disk, inPart, pass, goesBy, ready, changes, crashes>>

\* Every app it started listens, or was given up on.
Ends ==
    /\ pass /= "none"
    /\ pass' = "none"
    /\ UNCHANGED <<asked, heard, disk, inPart, up, goesBy, ready, changes, crashes>>

Crash ==
    /\ crashes < Crashes
    /\ crashes' = crashes + 1
    /\ \E r \in up : up' = up \ {r}
    /\ UNCHANGED <<asked, heard, disk, inPart, pass, goesBy, ready, changes>>

Next ==
    \/ Change \/ Read \/ LooksLater \/ Starts \/ Ends \/ Crash
    \/ \E m \in Makers : WritesWhole(m) \/ Begins(m)

\* A pass may end without the app, given up on: the next one starts it.
Fairness ==
    /\ WF_vars(Read) /\ WF_vars(LooksLater) /\ SF_vars(Starts) /\ WF_vars(Ends)
    /\ \A m \in Makers : SF_vars(WritesWhole(m)) /\ SF_vars(Begins(m))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------

\* Who may ask is as the last table read says, whatever the apps are doing.
WhoMayAskAtOnce == disk.who = heard.who

\* While a pass is under way no read takes the app's visitors from a revision that answers to one that does not.
TakenFromNothingThatAnswers ==
    [][pass /= "none" /\ disk.rev \in up => disk'.rev \in up]_vars

\* The revision the control plane names is served in the end.
ServedInTheEnd == <>[](disk = asked /\ asked.rev \in up)
=============================================================================
