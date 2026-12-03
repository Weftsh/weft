------------------------------ MODULE NamesMC ------------------------------
(* One name of ours and one of the zone owner's, two places an app can run, two control planes. *)
EXTENDS Names

MCOurs == {"shop"}
MCTheirs == {"mail"}
MCValues == {{}, {"a1"}, {"a2"}}
MCPlanes == {"c1", "c2"}
=============================================================================
