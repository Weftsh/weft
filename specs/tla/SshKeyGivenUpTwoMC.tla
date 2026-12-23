------------------------- MODULE SshKeyGivenUpTwoMC -------------------------
(* Weft gives its key up by itself, on two control planes: two installs    *)
(* over SSH and one by the script, at once. Nobody rotates or revokes.     *)
EXTENDS SshKeyGivenUp

MCFresh == [r \in {} |-> "none"]
=============================================================================
