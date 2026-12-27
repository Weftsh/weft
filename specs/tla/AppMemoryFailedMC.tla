-------------------------- MODULE AppMemoryFailedMC --------------------------
(* The first deploy failed, so nothing of the app is routed, and the server *)
(* it moves to for memory is handed the next ones before the switch. B has  *)
(* room for the largest figure, and A only while the other app is not there.*)
EXTENDS AppMemoryClaims

MCCap == [s \in Servers |-> IF s = "B" THEN 4 ELSE 3]
=============================================================================
