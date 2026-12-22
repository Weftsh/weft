------------------------ MODULE EdgeAddressRegionsMC ------------------------
(* One control plane and three servers, one of them in another region than  *)
(* the address, with up to three failures, recoveries or drains.           *)
EXTENDS EdgeAddress

MCPlanes == {"p1"}
MCServers == {"s1", "s2", "s3"}
MCNear == {"s1", "s2"}
=============================================================================
