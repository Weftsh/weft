---------------------------- MODULE SpreadMemoryMC ----------------------------
(* The home and two other servers, one with an older agent, and room for the  *)
(* largest figure on each only while the other app is not there.              *)
EXTENDS SpreadMemory

MCCap == [s \in Servers |-> 3]
=============================================================================
