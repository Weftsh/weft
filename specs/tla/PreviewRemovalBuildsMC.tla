----------------------- MODULE PreviewRemovalBuildsMC -----------------------
(* Production, the server's builds and the bucket: what must never happen. Two deployments, made and removed by hand. *)
EXTENDS PreviewRemovalClaims

MCPlanes == {"p1", "p2"}
=============================================================================
