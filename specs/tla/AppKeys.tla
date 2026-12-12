------------------------------ MODULE AppKeys ------------------------------
(***************************************************************************)
(* Rotating production's own key (decision 0187; crates/domain/src/        *)
(* app_key.rs, bins/control-plane/src/http/app_key.rs). Production's key    *)
(* carries a generation; the control plane refuses a production key older   *)
(* than the project's. A rotation moves the generation on and, unless Mode  *)
(* is "noredeploy", deploys production again: a new revision.               *)
(*                                                                          *)
(* A revision is built on any server that claims it, the first time and     *)
(* again later (a rebuild on a server that lacks it, a spread). A claim     *)
(* reads the project's generation, then records it for the revision if      *)
(* nothing is recorded yet, and the copy it builds holds the recorded one.  *)
(* Mode "overwrite" records what the claim read whatever was recorded, and  *)
(* the copy holds what it read. A job is delivered to production with the   *)
(* key its revision records, which each copy compares with the one it      *)
(* holds. A revision goes live once a copy of it is built, unless           *)
(* production serves a newer one (decision 0109: never older code).         *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Servers,
    MaxGen,     \* how many rotations
    Mode

None == MaxGen + 1
Revs == 1..(MaxGen + 1)        \* revision 1, then one deployed by each rotation
Copies == Revs \X Servers
Gens == 0..MaxGen

VARIABLES
    gen,        \* the project's production key generation
    made,       \* the revisions deployed so far
    given,      \* the generation each revision records, or None
    read,       \* the generation a claim of each copy read, or None
    held,       \* the generation each built copy holds, or None
    serving     \* the revision production serves

vars == <<gen, made, given, read, held, serving>>

TypeOK ==
    /\ gen \in Gens
    /\ made \subseteq Revs
    /\ given \in [Revs -> Gens \cup {None}]
    /\ read \in [Copies -> Gens \cup {None}]
    /\ held \in [Copies -> Gens \cup {None}]
    /\ serving \in made

\* Revision 1 serves production, built on one server before any rotation.
Init ==
    /\ gen = 0
    /\ made = {1}
    /\ given = [r \in Revs |-> IF r = 1 THEN 0 ELSE None]
    /\ read = [c \in Copies |-> None]
    /\ \E s \in Servers : held = [c \in Copies |-> IF c = <<1, s>> THEN 0 ELSE None]
    /\ serving = 1

Rotate ==
    /\ gen < MaxGen
    /\ gen' = gen + 1
    /\ made' = IF Mode = "noredeploy" THEN made ELSE made \cup {gen + 2}
    /\ UNCHANGED <<given, read, held, serving>>

\* A server claims a build of r: it reads the project's generation.
ClaimRead(r, s) ==
    /\ r \in made
    /\ held[<<r, s>>] = None
    /\ read[<<r, s>>] = None
    /\ read' = [read EXCEPT ![<<r, s>>] = gen]
    /\ UNCHANGED <<gen, made, given, held, serving>>

\* It records what it read unless the revision records one already, and the copy holds the recorded one.
ClaimRecord(r, s) ==
    /\ read[<<r, s>>] # None
    /\ held[<<r, s>>] = None
    /\ LET kept == IF Mode = "overwrite" \/ given[r] = None THEN read[<<r, s>>] ELSE given[r]
           holds == IF Mode = "overwrite" THEN read[<<r, s>>] ELSE kept
       IN /\ given' = [given EXCEPT ![r] = kept]
          /\ held' = [held EXCEPT ![<<r, s>>] = holds]
    /\ UNCHANGED <<gen, made, read, serving>>

Live(r) ==
    /\ r > serving
    /\ \E s \in Servers : held[<<r, s>>] # None
    /\ serving' = r
    /\ UNCHANGED <<gen, made, given, read, held>>

Next ==
    \/ Rotate
    \/ \E r \in Revs, s \in Servers : ClaimRead(r, s) \/ ClaimRecord(r, s)
    \/ \E r \in Revs : Live(r)

Fairness ==
    /\ \A r \in Revs, s \in Servers : WF_vars(ClaimRead(r, s)) /\ WF_vars(ClaimRecord(r, s))
    /\ \A r \in Revs : WF_vars(Live(r))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
(* Every built copy holds the key its revision records, so a job delivered  *)
(* with that key is taken by whichever copy it reaches.                    *)
HeldAsRecorded == \A c \in Copies : held[c] # None => held[c] = given[c[1]]

(* No revision records a generation the project has not reached.            *)
NoneAhead == \A r \in Revs : given[r] # None => given[r] <= gen

(* After each rotation, production comes to serve an app holding a key at   *)
(* least that new: one the control plane takes.                             *)
ProductionTakesTheNewKey ==
    \A g \in 1..MaxGen : (gen = g) ~> (given[serving] # None /\ given[serving] >= g)
=============================================================================
