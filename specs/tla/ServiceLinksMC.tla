--------------------------- MODULE ServiceLinksMC ---------------------------
(* Two services on one port, in production and preview.                    *)
EXTENDS ServiceLinks

MCServices == {"a", "b"}
MCPort == [s \in MCServices |-> 1]
MCEnvs == {"production", "preview"}
=============================================================================
