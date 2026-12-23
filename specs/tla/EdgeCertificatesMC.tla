------------------------- MODULE EdgeCertificatesMC -------------------------
(* One name, the router of its app's server, and an address that moves     *)
(* between two servers that work and two that are dead.                    *)
EXTENDS EdgeCertificates

MCWorking == {"w1", "w2"}
MCDead == {"d1", "d2"}
=============================================================================
