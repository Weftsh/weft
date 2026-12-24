-------------------------- MODULE PreviewRemovalMC --------------------------
(* GitHub's word, a person's removals and production: what must never happen. Two deployments of the branch,
   production's own, two control planes, one revision kept for rollback. *)
EXTENDS PreviewRemovalClaims

MCPlanes == {"p1", "p2"}
=============================================================================
