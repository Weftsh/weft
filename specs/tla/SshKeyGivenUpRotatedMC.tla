----------------------- MODULE SshKeyGivenUpRotatedMC -----------------------
(* Weft gives its key up by itself, on two control planes: an install over *)
(* SSH and one by the script, beside a rotation. Nobody revokes, so the    *)
(* key the rotation stores in place of the held one has still to go.       *)
EXTENDS SshKeyGivenUp

MCFresh == [r \in {"r1"} |-> "k1"]
=============================================================================
