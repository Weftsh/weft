------------------------- MODULE BackgroundJobsMC -------------------------
(* Two agents, three attempts, one stop; leases of three ticks, a wait for the table and backoffs of one. *)
EXTENDS BackgroundJobs

MCServers == {"s1", "s2"}
=============================================================================
