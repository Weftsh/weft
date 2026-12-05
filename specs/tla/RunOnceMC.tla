----------------------------- MODULE RunOnceMC ------------------------------
(* A one-off command's job (decision 0083): JobLease with one attempt, two   *)
(* agents, two renewals, leases of two ticks. JobLeaseMC checks a build's    *)
(* three attempts; this checks that a run is never at work on two servers.   *)
EXTENDS JobLease

MCServers == {"s1", "s2"}
=============================================================================
