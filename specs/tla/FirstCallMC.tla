---------------------------- MODULE FirstCallMC -----------------------------
(* Three calls of the server's team and two of another's. *)
EXTENDS FirstCall

MCCalls == {"a1", "a2", "a3", "b1", "b2"}
MCTeamOf == [c \in MCCalls |-> IF c \in {"b1", "b2"} THEN "team_b" ELSE "team_a"]
=============================================================================
