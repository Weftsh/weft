--------------------------- MODULE SshKeyGivenUpMC ---------------------------
(* Weft gives its key up by itself, on two control planes: an install over *)
(* SSH and one by the script, beside a rotation and a revocation.          *)
EXTENDS SshKeyGivenUp

MCFresh == [r \in {"r1"} |-> "k1"]
=============================================================================
