------------------------- MODULE ReferralPassManyMC -------------------------
(* One control plane that takes two at a time, of three. *)
EXTENDS ReferralPass

MCPlanes == {"a"}
MCReferrals == 1..3
=============================================================================
