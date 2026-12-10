---------------------------- MODULE CallerPortsMC ----------------------------
(* Two apps and one port, so the port is always handed from one to the     *)
(* other.                                                                  *)
EXTENDS CallerPorts

MCApps == {"a1", "a2"}
MCPorts == {"p1"}
=============================================================================
