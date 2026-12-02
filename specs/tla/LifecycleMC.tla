---------------------------- MODULE LifecycleMC ----------------------------
(* Model values for TLC: two servers, so a wake can move the app, and three *)
(* requests, so requests can arrive in every state, including mid-wake.     *)
EXTENDS Lifecycle

MCServers == {"s1", "s2"}
MCRequests == {"r1", "r2", "r3"}
=============================================================================
