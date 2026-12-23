------------------------ MODULE FactoryClaimsAccountMC ------------------------
(* Two agents and one that was told the wrong account claim an item while  *)
(* one moves it on.                                                        *)
EXTENDS FactoryClaims

MCAskers == {"a1", "a2", "a3"}
MCMistaken == {"a3"}
MCMovers == {"m1"}
=============================================================================
