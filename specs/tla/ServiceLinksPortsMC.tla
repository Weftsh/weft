------------------------ MODULE ServiceLinksPortsMC ------------------------
(* Two services with no port and one that has one: none is in another's way. *)
EXTENDS ServiceLinks

MCServices == {"a", "c", "d"}
MCPort == [s \in MCServices |-> IF s = "a" THEN 1 ELSE 0]
MCEnvs == {"production"}
=============================================================================
