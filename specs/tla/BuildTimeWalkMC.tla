--------------------------- MODULE BuildTimeWalkMC ---------------------------
(* The walk of a pull request (walk.yml), in the words of its clean builds:  *)
(* "signed" is that it is out of draft, and "slow" a commit that reaches     *)
(* areas a draft does not walk, so "failed" is a walk that left them out.    *)
(* Out of draft, back again, for which GitHub sends no event, and out of it  *)
(* once more, with one push at any moment.                                   *)
EXTENDS BuildTime
=============================================================================
