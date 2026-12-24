-------------------------- MODULE ReferralRewardMC --------------------------
(* One control plane handling the event, one pass that looks without it. *)
EXTENDS ReferralReward

MCHooks == {"hook"}
MCPasses == {"pass"}
MCNoPasses == {}
MCCustomers == {"x", "y", "z"}
=============================================================================
