---------------------------- MODULE ServiceLinks ----------------------------
(* Links of a team's services to one project (issue #2265, decision 2051;  *)
(* crates/adapters/postgres/src/marketplace_links.rs).                     *)
(*                                                                         *)
(* In an app every service's name is 127.0.0.1, and the port alone decides *)
(* which one answers. A link holds the project, looks which services it is *)
(* linked to, and then writes its links and variables in one step, or is   *)
(* refused. Meanwhile others link, unlink and delete services, the team    *)
(* takes a variable out, and the project is deleted, all at any moment.    *)
(*                                                                         *)
(* Mode "careful" is the store. "shares": links hold the project against   *)
(* its deletion, and not against each other. "unheld": a link holds        *)
(* nothing. "variables": a link is refused for a variable of the other     *)
(* service, not for the link. "halves": the variables are written before   *)
(* the look, and stay. "everywhere": a link in the other environment       *)
(* refuses too. "itself": the service's own link refuses it. "portless":   *)
(* two services with no port count as on one.                              *)
EXTENDS Naturals

CONSTANTS Services, Port, NoPort, Envs, Mode

VARIABLES
    links,   \* <<service, environment>>: the links that are written
    vars,    \* <<service, environment>>: where a variable the service wrote is, each service's of a name of its own
    step,    \* of each service's link: "asked", "held", "looked", or how the last ended (Endings)
    wants,   \* the environments it was asked for
    project  \* the project is there

vars_all == <<links, vars, step, wants, project>>

\* "idle": none was asked for yet. "gone": the project was. "stopped": the control plane did, in the middle.
Endings == {"idle", "linked", "refused", "gone", "stopped"}

TypeOK ==
    /\ links \subseteq Services \X Envs
    /\ vars \subseteq Services \X Envs
    /\ step \in [Services -> Endings \cup {"asked", "held", "looked"}]
    /\ wants \in [Services -> SUBSET Envs]
    /\ project \in BOOLEAN

Init ==
    /\ links = {} /\ vars = {} /\ project = TRUE
    /\ step = [s \in Services |-> "idle"]
    /\ wants = [s \in Services |-> {}]

Holding == {s \in Services : step[s] \in {"held", "looked"}}

Resting(s) == step[s] \in Endings

Ask(s) ==
    /\ Resting(s) /\ project
    /\ \E es \in SUBSET Envs \ {{}} : wants' = [wants EXCEPT ![s] = es]
    /\ step' = [step EXCEPT ![s] = "asked"]
    /\ UNCHANGED <<links, vars, project>>

End(s, as) == step' = [step EXCEPT ![s] = as] /\ wants' = [wants EXCEPT ![s] = {}]

\* The project's row, taken for itself. One that is gone ends the link.
Hold(s) ==
    /\ step[s] = "asked"
    /\ Mode \in {"shares", "unheld"} \/ Holding = {}
    /\ IF project
         THEN step' = [step EXCEPT ![s] = "held"] /\ UNCHANGED wants
         ELSE End(s, "gone")
    /\ UNCHANGED <<links, vars, project>>

SamePort(s, t) == Port[s] = Port[t] /\ (Port[s] /= NoPort \/ Mode = "portless")

\* What the look finds in the way of the link of s.
InTheWay(s) ==
    \E l \in (IF Mode = "variables" THEN vars ELSE links) :
        /\ l[1] /= s \/ Mode = "itself"
        /\ l[2] \in wants[s] \/ Mode = "everywhere"
        /\ SamePort(s, l[1])

Look(s) ==
    /\ step[s] = "held"
    /\ vars' = IF Mode = "halves" THEN vars \cup ({s} \X wants[s]) ELSE vars
    /\ IF InTheWay(s)
         THEN End(s, "refused")
         ELSE step' = [step EXCEPT ![s] = "looked"] /\ UNCHANGED wants
    /\ UNCHANGED <<links, project>>

Write(s) ==
    /\ step[s] = "looked"
    /\ links' = links \cup ({s} \X wants[s])
    /\ vars' = vars \cup ({s} \X wants[s])
    /\ End(s, "linked")
    /\ UNCHANGED project

\* An unlink, or a delete where it is of every environment. It holds the service's row, as the link of s does from the
\* start, and not the project's. A control plane that stops in the middle of a link leaves nothing of it: Stop.
Unlink(s) ==
    /\ step[s] \notin {"held", "looked"}
    /\ \E es \in SUBSET Envs :
        /\ \E e \in es : <<s, e>> \in links
        /\ links' = links \ ({s} \X es)
        /\ vars' = vars \ ({s} \X es)
    /\ UNCHANGED <<step, wants, project>>

Stop(s) == ~Resting(s) /\ End(s, "stopped") /\ UNCHANGED <<links, vars, project>>

\* `weft env unset`: the link stays.
Unset == \E v \in vars : vars' = vars \ {v} /\ UNCHANGED <<links, step, wants, project>>

\* Takes the project's row for itself, and all that is the project's in the same step.
DeleteProject ==
    /\ project /\ (Holding = {} \/ Mode = "unheld")
    /\ project' = FALSE /\ links' = {} /\ vars' = {}
    /\ UNCHANGED <<step, wants>>

Rest == ~project /\ (\A s \in Services : Resting(s)) /\ UNCHANGED vars_all

Next ==
    \/ \E s \in Services : Ask(s) \/ Hold(s) \/ Look(s) \/ Write(s) \/ Unlink(s) \/ Stop(s)
    \/ Unset \/ DeleteProject \/ Rest

Spec ==
    /\ Init /\ [][Next]_vars_all
    /\ \A s \in Services : SF_vars_all(Hold(s)) /\ WF_vars_all(Look(s)) /\ WF_vars_all(Write(s))

-----------------------------------------------------------------------------

\* Of two services on one port an app reaches one: the project is never linked to both.
OneOnAPort ==
    \A k, l \in links : k[2] = l[2] /\ Port[k[1]] = Port[l[1]] /\ Port[k[1]] /= NoPort => k = l

\* Nothing is left of a link that was refused: a variable is there only beside its link.
NoVariableAlone == vars \subseteq links

\* Nothing is written for a project that is gone.
NothingOfTheGone == project \/ (links = {} /\ vars = {})

\* A link is refused only where another service on its port is linked in an environment it was asked for.
RefusedForAReason ==
    [][\A s \in Services : step[s] /= "refused" /\ step'[s] = "refused" =>
        \E l \in links : /\ l[1] /= s /\ l[2] \in wants[s]
                         /\ Port[l[1]] = Port[s] /\ Port[s] /= NoPort]_vars_all

\* A refusal changes no link and no variable.
ARefusalWritesNothing ==
    [][\A s \in Services : step[s] /= "refused" /\ step'[s] = "refused" => links' = links /\ vars' = vars]_vars_all

\* A link takes nothing away from another service.
OthersStay ==
    [][\A s \in Services : step[s] = "looked" /\ step'[s] = "linked" => links \subseteq links' /\ vars \subseteq vars']_vars_all

\* A link that is said to be made is, with its variables, in each environment it was asked for.
LinkedIsLinked ==
    [][\A s \in Services : step[s] /= "linked" /\ step'[s] = "linked" =>
        ({s} \X wants[s]) \subseteq (links' \cap vars')]_vars_all

\* Only of a project that is gone is it said.
GoneIsGone == [][\A s \in Services : step[s] /= "gone" /\ step'[s] = "gone" => ~project]_vars_all

\* Whoever asks is answered.
Answered == \A s \in Services : step[s] = "asked" ~> Resting(s)
=============================================================================
