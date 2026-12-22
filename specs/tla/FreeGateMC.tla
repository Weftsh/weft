------------------------------ MODULE FreeGateMC ------------------------------
(* Three apps, the first deployed twice.                                      *)
EXTENDS FreeGate

MCApps == {"shop", "blog", "docs"}
MCDeploys == {"shop1", "shop2", "blog1", "docs1"}
MCOf == [d \in MCDeploys |->
            CASE d \in {"shop1", "shop2"} -> "shop" [] d = "blog1" -> "blog" [] OTHER -> "docs"]
=============================================================================
