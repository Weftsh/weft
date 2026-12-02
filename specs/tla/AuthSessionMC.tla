--------------------------- MODULE AuthSessionMC ---------------------------
(* Two people, so one can be revoked while the other keeps working.         *)
EXTENDS AuthSession

MCPeople == {"ada", "eve"}
=============================================================================
