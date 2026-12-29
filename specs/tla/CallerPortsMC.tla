---------------------------- MODULE CallerPortsMC ----------------------------
(* Two apps and one port, so the port is always handed from one to the     *)
(* other, and two commands, which may be of one revision at once.          *)
EXTENDS CallerPorts

MCApps == {"a1", "a2"}
MCPorts == {"p1"}
MCCommands == {"c1", "c2"}
=============================================================================
