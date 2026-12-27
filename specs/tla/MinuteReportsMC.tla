--------------------------- MODULE MinuteReportsMC ---------------------------
(* Two projects, rows 1 to 5 and 6 to 10: of each the first server's minute, the second's, an old one, one the first *)
(* server writes again that is too old by the second's control plane, and one nobody touches. The first server's     *)
(* report is there twice, and the second time names the projects the other way round, as the second server does.     *)
EXTENDS MinuteReports

MCReports == {"first", "again", "second"}
MCWrites == [r \in MCReports |-> IF r = "second" THEN {2, 7} ELSE {1, 4, 6, 9}]
MCTooOld == [r \in MCReports |-> IF r = "second" THEN {3, 4, 8, 9} ELSE {3, 8}]
MCBefore == {3, 4, 5, 8, 9, 10}
MCFalling == {"again", "second"}
=============================================================================
