----------------------------- MODULE ImageStores -----------------------------
(***************************************************************************)
(* The stores a Dockerfile's builds keep their images in (decision 0220;   *)
(* crates/adapters/buildah/src/store.rs, build.rs, prune.rs): one of each  *)
(* project's, and one of a base image that projects start from.            *)
(*                                                                         *)
(* Builds and prunes act on them at once: a prune follows every build, and *)
(* the thread that watches the disk makes one of its own. A build holds    *)
(* its project's store until it ends. It takes the base image's store too, *)
(* pulls the image into it, notes in its project's store that this one     *)
(* reads it, and lets go of it. A prune has a store alone or passes it by, *)
(* and never waits. In a project's store it removes what no build uses,    *)
(* and the note with it once nothing there is made from the image. The     *)
(* base image's store it removes when no project's store has the note.     *)
(* Either may be stopped at any moment, and lets go of what it held.       *)
(*                                                                         *)
(* Mode "careful": a prune looks who reads the base image once it has that *)
(* store alone, and a build lets go of it after the note. "looks-first":   *)
(* the prune looks, then takes the store. "lets-go-first": the build lets  *)
(* go of it, then writes the note. "unlocked": a prune goes into a         *)
(* project's store whether a build uses it or not.                         *)
(***************************************************************************)
EXTENDS FiniteSets

CONSTANTS
    Projects,
    Prunes,
    Base,
    None,
    Mode

VARIABLES
    build,  \* build[p]: how far the build of p is
    noted,  \* the projects whose store says that it reads the base image
    there,  \* whether the base image is in its store
    prune,  \* prune[a]: what the prune a is at
    on      \* on[a]: the store it is at, or None

vars == <<build, noted, there, prune, on>>

TypeOK ==
    /\ build \in [Projects -> {"none", "opened", "pulling", "pulled", "let go", "on base", "without"}]
    /\ noted \subseteq Projects
    /\ there \in BOOLEAN
    /\ prune \in [Prunes -> {"none", "inside", "has base", "saw none", "removes"}]
    /\ on \in [Prunes -> Projects \cup {Base, None}]

Init ==
    /\ build = [p \in Projects |-> "none"]
    /\ noted = {}
    /\ there = FALSE
    /\ prune = [a \in Prunes |-> "none"]
    /\ on = [a \in Prunes |-> None]

\* Who holds a store: builds share one, a prune has it alone.
HoldsBase(p) == build[p] \in {"pulling", "pulled"}
HadAlone(store) == \E a \in Prunes : on[a] = store

Step(p, from, to) == build[p] = from /\ build' = [build EXCEPT ![p] = to]
Turn(a, from, to, store) ==
    /\ prune[a] = from
    /\ prune' = [prune EXCEPT ![a] = to]
    /\ on' = [on EXCEPT ![a] = store]

---------------------------------------------------------------------------
\* A build. It waits for a store that is had alone.

Open(p) ==
    /\ Mode = "unlocked" \/ ~HadAlone(p)
    /\ Step(p, "none", "opened")
    /\ UNCHANGED <<noted, there, prune, on>>

TakeBase(p) ==
    /\ ~HadAlone(Base)
    /\ Step(p, "opened", "pulling")
    /\ UNCHANGED <<noted, there, prune, on>>

\* Nothing is pulled where the image is there already.
Pull(p) ==
    /\ Step(p, "pulling", "pulled")
    /\ there' = TRUE
    /\ UNCHANGED <<noted, prune, on>>

\* The registry does not give it: the build goes on with no note, and asks for the image itself.
PullFails(p) ==
    /\ ~there
    /\ Step(p, "pulling", "without")
    /\ UNCHANGED <<noted, there, prune, on>>

\* The note, and then the base image's store let go of.
Note(p) ==
    /\ Mode /= "lets-go-first"
    /\ Step(p, "pulled", "on base")
    /\ noted' = noted \cup {p}
    /\ UNCHANGED <<there, prune, on>>

\* "lets-go-first": the two the other way round.
LetGo(p) ==
    /\ Mode = "lets-go-first"
    /\ Step(p, "pulled", "let go")
    /\ UNCHANGED <<noted, there, prune, on>>

NoteLate(p) ==
    /\ Step(p, "let go", "on base")
    /\ noted' = noted \cup {p}
    /\ UNCHANGED <<there, prune, on>>

End(p) ==
    /\ build[p] \in {"on base", "without"}
    /\ build' = [build EXCEPT ![p] = "none"]
    /\ UNCHANGED <<noted, there, prune, on>>

\* Stopped at its time, or with its agent, wherever it is.
BuildStops(p) ==
    /\ build[p] /= "none"
    /\ build' = [build EXCEPT ![p] = "none"]
    /\ UNCHANGED <<noted, there, prune, on>>

---------------------------------------------------------------------------
\* A prune. It takes only what nobody holds.

GoInside(a, p) ==
    /\ ~HadAlone(p)
    /\ Mode = "unlocked" \/ build[p] = "none"
    /\ Turn(a, "none", "inside", p)
    /\ UNCHANGED <<build, noted, there>>

\* Something there is made from the base image still, or nothing is, or the store went whole.
Clear(a) ==
    /\ noted' \in {noted, noted \ {on[a]}}
    /\ Turn(a, "inside", "none", None)
    /\ UNCHANGED <<build, there>>

BaseIsFree == ~HadAlone(Base) /\ \A p \in Projects : ~HoldsBase(p)

HaveBase(a) ==
    /\ Mode /= "looks-first"
    /\ BaseIsFree
    /\ Turn(a, "none", "has base", Base)
    /\ UNCHANGED <<build, noted, there>>

Look(a) ==
    /\ IF noted = {} THEN Turn(a, "has base", "removes", Base) ELSE Turn(a, "has base", "none", None)
    /\ UNCHANGED <<build, noted, there>>

\* "looks-first": the two the other way round.
LookFirst(a) ==
    /\ Mode = "looks-first"
    /\ noted = {}
    /\ Turn(a, "none", "saw none", None)
    /\ UNCHANGED <<build, noted, there>>

HaveBaseLate(a) ==
    /\ IF BaseIsFree THEN Turn(a, "saw none", "removes", Base) ELSE Turn(a, "saw none", "none", None)
    /\ UNCHANGED <<build, noted, there>>

\* Moved out of the builds' way in one step, and removed from there.
Remove(a) ==
    /\ Turn(a, "removes", "none", None)
    /\ there' = FALSE
    /\ UNCHANGED <<build, noted>>

PruneStops(a) ==
    /\ prune[a] /= "none"
    /\ prune' = [prune EXCEPT ![a] = "none"]
    /\ on' = [on EXCEPT ![a] = None]
    /\ UNCHANGED <<build, noted, there>>

---------------------------------------------------------------------------
BuildGoesOn(p) == Pull(p) \/ PullFails(p) \/ Note(p) \/ LetGo(p) \/ NoteLate(p) \/ End(p)
PruneGoesOn(a) == Clear(a) \/ Look(a) \/ HaveBaseLate(a) \/ Remove(a)

Next ==
    \/ \E p \in Projects : Open(p) \/ TakeBase(p) \/ BuildGoesOn(p) \/ BuildStops(p)
    \/ \E a \in Prunes : PruneGoesOn(a) \/ HaveBase(a) \/ LookFirst(a) \/ PruneStops(a)
    \/ \E a \in Prunes, p \in Projects : GoInside(a, p)

\* A prune lets go of what it has, and a build that waits for a store has it at some time that it is free.
Spec ==
    /\ Init
    /\ [][Next]_vars
    /\ \A p \in Projects : WF_vars(BuildGoesOn(p)) /\ SF_vars(TakeBase(p))
    /\ \A a \in Prunes : WF_vars(PruneGoesOn(a))

\* The base image a build noted is there, and noted, until the build ends.
BuildKeepsItsBase == \A p \in Projects : build[p] = "on base" => there /\ p \in noted

\* So is one that anything a project's store holds may be made from, for the project's next build.
NotedIsThere == noted /= {} => there

\* No prune is in a store that a build uses.
UsedIsLeftAlone ==
    \A a \in Prunes, p \in Projects :
        /\ on[a] = p => build[p] = "none"
        /\ on[a] = Base => ~HoldsBase(p)

\* No build waits for good.
BuildsEnd == \A p \in Projects : build[p] /= "none" ~> build[p] = "none"
=============================================================================
