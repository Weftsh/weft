------------------------------ MODULE AppKeys ------------------------------
(***************************************************************************)
(* Production's own key: rotated alone (decision 0187), and never one that  *)
(* a preview holds (decision 0248; crates/domain/src/app_key.rs,            *)
(* crates/application/src/{promoting,production_keys}.rs,                   *)
(* bins/control-plane/src/http/app_key.rs). Production's key carries a      *)
(* generation; the control plane refuses a production key older than the    *)
(* project's. A rotation moves the generation on and, unless Mode is        *)
(* "noredeploy", deploys production again: a new revision.                  *)
(*                                                                          *)
(* A revision is built on any server that claims it, the first time and     *)
(* again later (a rebuild on a server that lacks it, a spread). A claim     *)
(* reads the project's generation, then records it for the revision if      *)
(* nothing is recorded yet, and the copy it builds holds the recorded one.  *)
(* Mode "overwrite" records what the claim read whatever was recorded, and  *)
(* the copy holds what it read. A preview's copy holds the previews' key,   *)
(* which never changes. A job is delivered to production with the key its   *)
(* revision records, which each copy compares with the one it holds. A      *)
(* revision of production goes live once a copy of it is built, unless      *)
(* production serves a newer one (decision 0109: never older code), was     *)
(* rolled back, or a person passed over it (decision 0040).                 *)
(*                                                                          *)
(* Preview is ready from the start, and at most MaxActs times a person      *)
(* promotes it, promotes a revision of production, rolls back, or pushes    *)
(* to the production branch. Promoting a preview deploys its commit as      *)
(* production's: a new revision, asked for, which passes over every one     *)
(* made before it. Promoted again while that is still being built, it is    *)
(* the same revision, if nothing newer was made. Mode "alias" points        *)
(* production at the preview itself, whose copies hold the previews' key    *)
(* (the code before 0248). Mode "late" lets a build asked for go live after *)
(* a person chose something else since. Mode "reuse" answers a promote with *)
(* the build under way though something newer was made, which it never      *)
(* takes production from.                                                   *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Servers,
    MaxGen,     \* how many rotations
    MaxActs,    \* how many promotes, rollbacks and pushes
    Pushes,     \* whether anyone pushes
    Mode

None == MaxGen + 1
Previews == MaxGen + 2         \* the key every preview holds
Preview == 1
First == 2                     \* what production serves at first
Revs == 1..(First + MaxGen + MaxActs)
Copies == Revs \X Servers
Gens == 0..MaxGen

VARIABLES
    gen,        \* the project's production key generation
    made,       \* the newest revision deployed so far
    given,      \* the generation each revision records, or None
    read,       \* the generation a claim of each copy read, or None
    held,       \* the generation each built copy holds, Previews, or None
    serving,    \* the revision production serves
    before,     \* the one it served before, or serving when there is none to go back to
    waits,      \* production was rolled back, and nothing was promoted since
    passed,     \* the revisions a person passed over
    asked,      \* the revisions made by promoting a preview
    left,       \* of those, the ones a person has chosen something else since
    answer,     \* what the last promote of the preview answered, and the newest revision made then, or NoAnswer
    acts

alias == <<serving, before, waits, passed>>
person == <<asked, left, answer, acts>>
NoAnswer == <<0, 0>>
vars == <<gen, made, given, read, held, alias, person>>

Built(r) == \E s \in Servers : held[<<r, s>>] # None

TypeOK ==
    /\ gen \in Gens
    /\ made \in Revs
    /\ given \in [Revs -> Gens \cup {None}]
    /\ read \in [Copies -> Gens \cup {None}]
    /\ held \in [Copies -> Gens \cup {None, Previews}]
    /\ serving \in 1..made /\ before \in 1..made
    /\ waits \in BOOLEAN
    /\ passed \subseteq Revs /\ asked \subseteq Revs /\ left \subseteq asked
    /\ answer \in {NoAnswer} \cup (Revs \X Revs)
    /\ acts \in 0..MaxActs

\* The preview and production's first revision, each built on one server before any rotation.
Init ==
    /\ gen = 0
    /\ made = First
    /\ given = [r \in Revs |-> IF r = First THEN 0 ELSE None]
    /\ read = [c \in Copies |-> None]
    /\ \E s \in Servers : held = [c \in Copies |->
           IF c = <<First, s>> THEN 0 ELSE IF c = <<Preview, s>> THEN Previews ELSE None]
    /\ serving = First /\ before = First
    /\ waits = FALSE
    /\ passed = {} /\ asked = {} /\ left = {}
    /\ answer = NoAnswer
    /\ acts = 0

\* Production is deployed again: its newest revision, or the one it serves while rolled back. One made of a revision
\* asked for is asked for as that one was.
Rotate ==
    /\ gen < MaxGen
    /\ gen' = gen + 1
    /\ IF Mode = "noredeploy"
       THEN UNCHANGED <<made, asked, left>>
       ELSE LET from == IF waits THEN serving ELSE made
            IN /\ made' = made + 1
               /\ asked' = asked \cup (IF from \in asked THEN {made + 1} ELSE {})
               /\ UNCHANGED left
    /\ UNCHANGED <<given, read, held, alias, answer, acts>>

\* A server claims a build of r: it reads the project's generation.
ClaimRead(r, s) ==
    /\ r <= made /\ r # Preview
    /\ held[<<r, s>>] = None
    /\ read[<<r, s>>] = None
    /\ read' = [read EXCEPT ![<<r, s>>] = gen]
    /\ UNCHANGED <<gen, made, given, held, alias, person>>

\* It records what it read unless the revision records one already, and the copy holds the recorded one.
ClaimRecord(r, s) ==
    /\ read[<<r, s>>] # None
    /\ held[<<r, s>>] = None
    /\ LET kept == IF Mode = "overwrite" \/ given[r] = None THEN read[<<r, s>>] ELSE given[r]
           holds == IF Mode = "overwrite" THEN read[<<r, s>>] ELSE kept
       IN /\ given' = [given EXCEPT ![r] = kept]
          /\ held' = [held EXCEPT ![<<r, s>>] = holds]
    /\ UNCHANGED <<gen, made, read, alias, person>>

Live(r) ==
    /\ r > serving /\ r # Preview
    /\ ~waits
    /\ r \notin passed
    /\ Built(r)
    /\ serving' = r /\ before' = serving
    /\ UNCHANGED <<gen, made, given, read, held, waits, passed, person>>

\* A push to the production branch: a newer revision of production, which nobody asked for.
Push ==
    /\ Pushes
    /\ acts < MaxActs
    /\ acts' = acts + 1
    /\ made' = made + 1
    /\ UNCHANGED <<gen, given, read, held, alias, asked, left, answer>>

\* The builds of the preview still being made that a promote of it is answered with.
UnderWay == {r \in asked : ~Built(r) /\ (r = made \/ Mode = "reuse")}

\* A person promotes the preview.
PromotePreview ==
    /\ acts < MaxActs
    /\ acts' = acts + 1
    /\ waits' = FALSE
    /\ IF Mode = "alias"
       THEN /\ serving # Preview
            /\ serving' = Preview /\ before' = serving
            /\ left' = asked
            /\ UNCHANGED <<made, asked, passed, answer>>
       ELSE \E r \in IF UnderWay = {} THEN {made + 1} ELSE UnderWay :
            /\ made' = IF r > made THEN r ELSE made
            /\ asked' = asked \cup {r}
            /\ left' = asked \ {r}
            /\ passed' = 1..(r - 1)
            /\ answer' = <<r, made'>>
            /\ UNCHANGED <<serving, before>>
    /\ UNCHANGED <<gen, given, read, held>>

\* A person promotes a revision made as production's, passing over the newer ones that stand ready, and those asked for.
Choose(r) ==
    /\ acts < MaxActs
    /\ r # Preview /\ r # serving /\ Built(r)
    /\ acts' = acts + 1
    /\ serving' = r /\ before' = serving
    /\ waits' = FALSE
    /\ passed' = {q \in (r + 1)..made : Built(q) \/ (q \in asked /\ Mode # "late")}
    /\ left' = asked \ {r}
    /\ answer' = NoAnswer
    /\ UNCHANGED <<gen, made, given, read, held, asked>>

Rollback ==
    /\ acts < MaxActs
    /\ before # serving
    /\ acts' = acts + 1
    /\ serving' = before
    /\ waits' = TRUE
    /\ left' = asked
    /\ answer' = NoAnswer
    /\ UNCHANGED <<gen, made, given, read, held, before, passed, asked>>

Next ==
    \/ Rotate
    \/ \E r \in Revs, s \in Servers : ClaimRead(r, s) \/ ClaimRecord(r, s)
    \/ \E r \in Revs : Live(r) \/ Choose(r)
    \/ Push
    \/ PromotePreview
    \/ Rollback

Fairness ==
    /\ \A r \in Revs, s \in Servers : WF_vars(ClaimRead(r, s)) /\ WF_vars(ClaimRecord(r, s))
    /\ \A r \in Revs : WF_vars(Live(r))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
(* Every built copy holds the key its revision records, so a job delivered  *)
(* with that key is taken by whichever copy it reaches. A preview's holds   *)
(* the previews', whatever production serves or served.                     *)
HeldAsRecorded ==
    \A c \in Copies : held[c] # None => held[c] = IF c[1] = Preview THEN Previews ELSE given[c[1]]

(* No copy of what production serves holds the key every preview holds.     *)
ProductionsKeyIsItsOwn == \A s \in Servers : held[<<serving, s>>] # Previews

(* No revision records a generation the project has not reached.            *)
NoneAhead == \A r \in Revs : given[r] # None => given[r] <= gen

(* A build asked for never takes production from what a person chose since. *)
ALaterChoiceHolds == [][\A r \in left : ~(Live(r))]_vars

(* After each rotation, production comes to serve an app holding a key at   *)
(* least that new: one the control plane takes. Unless a person rolled      *)
(* back or chose a revision, which may be from before it.                   *)
ProductionTakesTheNewKey ==
    \A g \in 1..MaxGen : (gen = g) ~>
        ((given[serving] # None /\ given[serving] >= g) \/ waits \/ passed # {})

(* A preview promoted comes to serve production, as the revision made of    *)
(* it, unless a person chose something else or a newer one went live.       *)
PromotedGoesLive == \A r \in Revs : (r \in asked) ~> (serving >= r \/ r \in left \/ waits)

(* Once everything made is built and nothing is left to go live, production *)
(* serves the revision the last promote of the preview was answered with,   *)
(* whatever was made before that promote, or one made since. It is a claim  *)
(* about where fairness leads, said as an invariant, which is checked far   *)
(* sooner.                                                                  *)
Settled == \A r \in First..made : Built(r) /\ ~(r > serving /\ ~waits /\ r \notin passed)
AnsweredIsServed ==
    (Settled /\ answer # NoAnswer) => (serving = answer[1] \/ serving > answer[2])
=============================================================================
