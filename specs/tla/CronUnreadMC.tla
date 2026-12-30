---------------------------- MODULE CronUnreadMC ----------------------------
(* CronFiring on one server whose clock is right and whose watermark stops being readable at most twice, before or   *)
(* after a restart. Minutes 0 to 4, and production there from the start or once a deploy is.                         *)
EXTENDS CronFiring

MCServers == {"s1"}
MCDrifting == {}
MCOffsets == {0}
=============================================================================
