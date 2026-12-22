---------------------------- MODULE PrerenderHosts ----------------------------
(***************************************************************************)
(* One prerendered page of an app with several names, kept once for each   *)
(* host it is asked at (decision 0148; bins/router/src/page_cache_hosts.rs *)
(* and prerender.rs).                                                      *)
(*                                                                         *)
(* A render of the page at a host holds that host's turn, sees the app's   *)
(* data as it starts, and writes what it made. The app changes its data    *)
(* and asks for the page to be rendered again at one host, meaning the     *)
(* page: the render that answers it flags the renders on their way at the  *)
(* other hosts, removes what is kept there, one after another, and then    *)
(* the app is answered. A render that finds itself flagged once it has     *)
(* written removes what it wrote. Two may ask at once, at two hosts.       *)
(*                                                                         *)
(* Mode "correct". "unflagged": what is kept elsewhere is removed, and a   *)
(* render on its way there, which may have read the data before it         *)
(* changed, is let be. "kept": a render the app asked for tells the other  *)
(* hosts only when its own answer was kept.                                *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Hosts,
    MaxData,            \* how many times the app's data changes
    MaxRevalidations,   \* how many times the app asks for the page to be rendered again
    Mode

VARIABLES
    data,           \* the app's data, by its version
    entry,          \* entry[h]: the data the page kept at h shows, or Nothing
    render,         \* render[h]: the render that holds h's turn, or Idle
    flagged,        \* the hosts whose render the app has asked again since
    owed,           \* the data the app was told every host would show
    revalidations

vars == <<data, entry, render, flagged, owed, revalidations>>

Nothing == MaxData + 1
NoOne == MaxData + 1
Idle == [at |-> "idle", seen |-> 0, owes |-> NoOne, left |-> {}]

Init ==
    /\ data = 0
    /\ entry = [h \in Hosts |-> Nothing]
    /\ render = [h \in Hosts |-> Idle]
    /\ flagged = {}
    /\ owed = 0
    /\ revalidations = 0

Start(h, owes) ==
    /\ render[h] = Idle
    /\ render' = [render EXCEPT ![h] = [at |-> "rendering", seen |-> data, owes |-> owes, left |-> {}]]
    /\ flagged' = flagged \ {h}
    /\ UNCHANGED <<data, entry, owed>>

\* A visitor finds nothing kept at h, or what is kept expired, which it may be at any time.
Ask(h) == Start(h, NoOne) /\ UNCHANGED revalidations

Revalidate(h) ==
    /\ revalidations < MaxRevalidations
    /\ revalidations' = revalidations + 1
    /\ Start(h, data)

Write(h) ==
    /\ render[h].at = "rendering"
    /\ entry' = [entry EXCEPT ![h] = render[h].seen]
    /\ render' = [render EXCEPT ![h].at = "written"]
    /\ UNCHANGED <<data, flagged, owed, revalidations>>

\* Whether it was flagged is looked at once it has written. One the app asked for goes on to the other hosts.
Look(h) ==
    /\ render[h].at = "written"
    /\ entry' = IF h \in flagged THEN [entry EXCEPT ![h] = Nothing] ELSE entry
    /\ LET tells == render[h].owes # NoOne /\ (Mode # "kept" \/ h \notin flagged)
           told == render[h].owes # NoOne /\ ~tells
       IN /\ render' = [render EXCEPT ![h] = IF tells THEN [@ EXCEPT !.at = "looked"] ELSE Idle]
          /\ owed' = IF told /\ render[h].owes > owed THEN render[h].owes ELSE owed
    /\ UNCHANGED <<data, flagged, revalidations>>

Flag(h) ==
    /\ render[h].at = "looked"
    /\ flagged' = IF Mode = "unflagged" THEN flagged
                  ELSE flagged \cup {o \in Hosts \ {h} : render[o] # Idle}
    /\ render' = [render EXCEPT ![h].at = "removing", ![h].left = Hosts \ {h}]
    /\ UNCHANGED <<data, entry, owed, revalidations>>

Remove(h, o) ==
    /\ render[h].at = "removing" /\ o \in render[h].left
    /\ entry' = [entry EXCEPT ![o] = Nothing]
    /\ render' = [render EXCEPT ![h].left = @ \ {o}]
    /\ UNCHANGED <<data, flagged, owed, revalidations>>

Answer(h) ==
    /\ render[h].at = "removing" /\ render[h].left = {}
    /\ owed' = IF render[h].owes > owed THEN render[h].owes ELSE owed
    /\ render' = [render EXCEPT ![h] = Idle]
    /\ UNCHANGED <<data, entry, flagged, revalidations>>

Change ==
    /\ data < MaxData
    /\ data' = data + 1
    /\ UNCHANGED <<entry, render, flagged, owed, revalidations>>

Next ==
    \/ \E h \in Hosts :
        \/ Ask(h) \/ Revalidate(h) \/ Write(h) \/ Look(h) \/ Flag(h) \/ Answer(h)
        \/ \E o \in Hosts : Remove(h, o)
    \/ Change

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
Steps == {"idle", "rendering", "written", "looked", "removing"}

TypeOK ==
    /\ data \in 0..MaxData
    /\ entry \in [Hosts -> 0..Nothing]
    /\ render \in [Hosts -> [at : Steps, seen : 0..MaxData, owes : 0..NoOne, left : SUBSET Hosts]]
    /\ flagged \subseteq Hosts
    /\ owed \in 0..MaxData
    /\ revalidations \in 0..MaxRevalidations

\* Once the app is told the page was rendered again, no host keeps an older one, but for the moment between a render's
\* writing it and its looking whether it was flagged.
EveryHostShowsTheChange ==
    \A h \in Hosts : render[h].at # "written" => entry[h] = Nothing \/ entry[h] >= owed
=============================================================================
