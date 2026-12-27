---------------------------- MODULE SpreadTable ----------------------------
(***************************************************************************)
(* One server's routing table, built while the store changes (decision     *)
(* 0178; `TeamReading::read` in                                            *)
(* bins/control-plane/src/http/routing_read.rs). Spreads.tla reads a table *)
(* in one step. Here where apps are placed and where they spread are read  *)
(* one after the other, as bins/control-plane/src/routing_reads.rs reads   *)
(* the stores in memory; Postgres is asked for both in one statement       *)
(* (decision 0265, crates/adapters/postgres/src/routing_look.rs), so       *)
(* there nothing lands between them. The failover changes both in one      *)
(* transaction when it makes a serving spread the home. What the table     *)
(* says is what the server's agent does: an app it does not name is        *)
(* stopped there.                                                          *)
(*                                                                         *)
(* One app and one server, B, on which the app may be placed, may spread,  *)
(* or neither. `First` is what the control plane reads first: "spreads" or *)
(* "placements".                                                           *)
(***************************************************************************)
CONSTANT First

ASSUME First \in {"spreads", "placements"}

VARIABLES
    home,       \* the app is placed on B
    spread,     \* the app's spread on B, by phase
    half,       \* what the first of the two reads said of B, while a table is being built; "none" while none is
    table,      \* the last table built names the app on B
    absent      \* the store has said, at some moment since that table was begun, that B does not run the app

vars == <<home, spread, half, table, absent>>

Phases == {"none", "starting", "serving", "leaving"}
Spreads(phase) == phase # "none"
Runs == home \/ Spreads(spread)

TypeOK ==
    /\ home \in BOOLEAN
    /\ spread \in Phases
    /\ half \in {"none", "yes", "no"}
    /\ table \in BOOLEAN
    /\ absent \in BOOLEAN

Init == home = FALSE /\ spread = "none" /\ half = "none" /\ table = FALSE /\ absent = TRUE

\* A change in the store: one transaction, seen by whoever reads after it.
Store(placed, phase) ==
    /\ home' = placed
    /\ spread' = phase
    /\ absent' = (absent \/ ~(placed \/ Spreads(phase)))
    /\ UNCHANGED <<half, table>>

\* A move of the app switches onto B, or off it.
Switch == spread = "none" /\ Store(~home, spread)
\* The spread's phases, as in Spreads.tla; "drop" ends it from any.
Spread == ~home /\ spread = "none" /\ Store(home, "starting")
Serve == spread = "starting" /\ Store(home, "serving")
Leave == spread = "serving" /\ Store(home, "leaving")
Drop == spread # "none" /\ Store(home, "none")
\* The home fails: the serving spread on B becomes the home, in one transaction.
Promote == ~home /\ spread = "serving" /\ Store(TRUE, "none")

Said(what) == IF what = "spreads" THEN Spreads(spread) ELSE home

Begin ==
    /\ half = "none"
    /\ half' = IF Said(First) THEN "yes" ELSE "no"
    /\ absent' = ~Runs
    /\ UNCHANGED <<home, spread, table>>

Finish ==
    /\ half # "none"
    /\ table' = (half = "yes" \/ Said(IF First = "spreads" THEN "placements" ELSE "spreads"))
    /\ half' = "none"
    /\ UNCHANGED <<home, spread, absent>>

Next == Switch \/ Spread \/ Serve \/ Leave \/ Drop \/ Promote \/ Begin \/ Finish

Spec == Init /\ [][Next]_vars

\* A table that leaves the app out of B was right at some moment while it was built: B's agent never stops a copy
\* the store has B run all along.
LeftOutOnlyWhenGone == half = "none" /\ ~table => absent
=============================================================================
