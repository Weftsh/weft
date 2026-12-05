------------------------------ MODULE SshKeyMC ------------------------------
(* Two rotations and a revocation, all at once, on a server that may not   *)
(* honour a line added.                                                    *)
EXTENDS SshKey

MCRotations == {"r1", "r2"}
MCRevokes == {"v1"}
MCFresh == [r \in MCRotations |-> IF r = "r1" THEN "k1" ELSE "k2"]
=============================================================================
