------------------------- MODULE AutoscalerKindsMC -------------------------
(* A production and a project's previews, on servers that take both, one or *)
(* neither, so a server may take one app and not the other. One instance,   *)
(* whose decision a person's change of the labels comes in between, or a    *)
(* deploy from a folder, of either app.                                     *)
EXTENDS AutoscalerClaims

MCServers == {"s1", "s2", "s3"}
MCApps == {"a1", "a2"}
MCScalers == {1}
MCKinds == {"prod", "preview"}
MCKindOf == [a \in MCApps |-> IF a = "a1" THEN "prod" ELSE "preview"]
MCRoom == [s \in MCServers |-> 3]
MCOrder == [a \in MCApps |-> IF a = "a1" THEN 1 ELSE 2]
MCFoldered == MCApps
MCStuck == {"a1"}
=============================================================================
