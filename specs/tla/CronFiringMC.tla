---------------------------- MODULE CronFiringMC ----------------------------
(* Two servers with their clocks right, minutes 0 to 4, production on either or neither, changing hands at once at
   most once, and by a move at most twice. *)
EXTENDS CronFiring

MCServers == {"s1", "s2"}
MCDrifting == {}
MCOffsets == {0}
=============================================================================
