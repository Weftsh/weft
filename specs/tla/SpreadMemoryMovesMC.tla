------------------------- MODULE SpreadMemoryMovesMC -------------------------
(* The home moves for a drain and its server fails, either one first, in a    *)
(* production that starts with any figure. One deploy after the first.        *)
EXTENDS SpreadMemory, TLC

MCCap == [s \in Servers |-> 3]

\* What each change of the home answers (`Lands`), printed and never refused: tools/check-specs.sh holds it to the `.rows`
\* file, and a test in crates/domain/src/app_figure_tests.rs holds `Say::landed` to that. The figure and mark of the
\* deploy with the say, what the app had, has, whether the agent takes figures, then the figure and mark after, and
\* whether the say stayed. No figure (0) is no say in the code.
Rows == home' = home \/ given[by] = 0
          \/ PrintT(<<"ROW", given[by], own, aside[home], aside'[home'], home' \notin older, given'[by], own', by' = by>>)
=============================================================================
