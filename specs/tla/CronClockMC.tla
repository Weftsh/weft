----------------------------- MODULE CronClockMC -----------------------------
(* CronFiring on one server whose clock is right, a minute ahead or three, and set at most twice: a small step      *)
(* back, a large one, and a large one that is then put forward again. Minutes 0 to 4, and production there from the *)
(* start or once a deploy is.                                                                                       *)
EXTENDS CronFiring

MCServers == {"s1"}
MCOffsets == {0, 1, 3}
=============================================================================
