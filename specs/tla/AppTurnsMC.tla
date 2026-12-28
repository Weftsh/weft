------------------------------ MODULE AppTurnsMC ------------------------------
(* Two apps, either of which may never listen, and three ports: which is   *)
(* which makes no difference to what must never happen.                    *)
EXTENDS AppTurnsClaims, TLC

Alike == {f @@ g : f \in Permutations(Apps), g \in Permutations(Ports)}
===============================================================================
