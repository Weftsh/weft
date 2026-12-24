---------------------------- MODULE StartChecksMC ----------------------------
(* Two runtimes, each killed at any step of its first start and started     *)
(* again beside the other, whatever still goes on of what it left.          *)
EXTENDS StartChecks
MCRuntimes == {"agent", "service"}
MCStarts == [r \in MCRuntimes |-> 2]
=============================================================================
