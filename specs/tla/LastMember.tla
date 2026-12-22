----------------------------- MODULE LastMember -----------------------------
(***************************************************************************)
(* The last member of a team that sign-up made (decision 0219;            *)
(* AccountStore::remove_unless_last).                                      *)
(*                                                                         *)
(* Members of one team remove each other and themselves, at the same      *)
(* moment or not, each asking the control plane. The last one cannot be    *)
(* removed: nobody could act for the team, or add anyone to it, again.     *)
(* Whoever is on the team may add anyone back meanwhile.                   *)
(*                                                                         *)
(* Mode "judged": the store judges who is left and removes in one step (in *)
(* Postgres, under a lock of the team's own). "read", as it was: the list  *)
(* of members was read first, and the removal was a second call.           *)
(***************************************************************************)
EXTENDS FiniteSets

CONSTANTS
    People,     \* everyone who may be on the team
    Mode

VARIABLES
    on,         \* who is on the team
    asked       \* each removal asked for and judged on a list read before, not yet made

vars == <<on, asked>>

TypeOK == on \subseteq People /\ asked \subseteq People

Init == on = People /\ asked = {}

May(who) == on # {who}

\* Someone on the team asks for `who` to be removed, themselves perhaps.
Remove(who) ==
    /\ on # {}
    /\ May(who)
    /\ IF Mode = "judged" THEN on' = on \ {who} /\ UNCHANGED asked
                          ELSE asked' = asked \cup {who} /\ UNCHANGED on

\* The second call, whatever the list says by now.
Make(who) ==
    /\ who \in asked
    /\ asked' = asked \ {who}
    /\ on' = on \ {who}

Add(who) ==
    /\ on # {}
    /\ on' = on \cup {who}
    /\ UNCHANGED asked

Next == \E who \in People : Remove(who) \/ Make(who) \/ Add(who)

Spec == Init /\ [][Next]_vars

(* Somebody can always act for the team. *)
SomebodyIsLeft == on # {}
=============================================================================
