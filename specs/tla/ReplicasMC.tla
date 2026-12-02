---------------------------- MODULE ReplicasMC ----------------------------
(* One replica serving, a deploy that may start two, one request in flight per replica at most. *)
EXTENDS Replicas

MCOld == {"o1"}
MCNew == {"n1", "n2"}
=============================================================================
