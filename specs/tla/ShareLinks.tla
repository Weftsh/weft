----------------------------- MODULE ShareLinks -----------------------------
(***************************************************************************)
(* Stopping one share link (decision 0186; crates/domain/src/access.rs,     *)
(* bins/router/src/preview.rs): a link is signed by the control plane and   *)
(* checked by a router on its own, so a link revoked is refused only by     *)
(* routers that read the link's id among the project's revoked links in the *)
(* routing table.                                                           *)
(*                                                                          *)
(* The control plane and the router each read their own clock, which may   *)
(* differ by up to Skew. A person revokes the link at any time. The router  *)
(* reads the routing table at any time, and the control plane builds it as  *)
(* the router asks, listing the link while it is revoked and its own clock  *)
(* reads under the link's end plus Keep. A visitor brings the link at any   *)
(* time: the router lets it in while its own clock reads under the link's   *)
(* end and the table it holds does not list the link.                       *)
(*                                                                          *)
(* Mode "careful": as above, Keep the most the clocks differ. "prompt":     *)
(* the table drops a revoked link as soon as the control plane's clock      *)
(* says it has run out (Keep is 0). "stateless": the router reads no list,  *)
(* as share links were before (decision 0020).                              *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Ends,       \* when the link runs out
    Skew,       \* the most the two clocks differ
    Keep,       \* how long after it runs out the table still lists a revoked link
    MaxTime,
    Mode

VARIABLES
    cp,         \* the control plane's clock
    rt,         \* the router's clock
    revoked,    \* the store says the link is revoked
    held,       \* the table the router holds lists the link
    heard,      \* the router has read a table built after the link was revoked
    breach      \* the router let the link in after it had heard it was revoked

vars == <<cp, rt, revoked, held, heard, breach>>

Diff(a, b) == IF a >= b THEN a - b ELSE b - a

TypeOK ==
    /\ cp \in 0..MaxTime
    /\ rt \in 0..MaxTime
    /\ Diff(cp, rt) <= Skew
    /\ revoked \in BOOLEAN
    /\ held \in BOOLEAN
    /\ heard \in BOOLEAN
    /\ breach \in BOOLEAN

Init ==
    /\ cp \in 0..Skew
    /\ rt \in 0..Skew
    /\ Diff(cp, rt) <= Skew
    /\ revoked = FALSE
    /\ held = FALSE
    /\ heard = FALSE
    /\ breach = FALSE

\* What the table lists for the link, built by the control plane at its own time.
Listed == revoked /\ cp < Ends + (IF Mode = "prompt" THEN 0 ELSE Keep)

TickControlPlane ==
    /\ cp < MaxTime
    /\ Diff(cp + 1, rt) <= Skew
    /\ cp' = cp + 1
    /\ UNCHANGED <<rt, revoked, held, heard, breach>>

TickRouter ==
    /\ rt < MaxTime
    /\ Diff(cp, rt + 1) <= Skew
    /\ rt' = rt + 1
    /\ UNCHANGED <<cp, revoked, held, heard, breach>>

Revoke ==
    /\ ~revoked
    /\ revoked' = TRUE
    /\ UNCHANGED <<cp, rt, held, heard, breach>>

ReadTable ==
    /\ held' = Listed
    /\ heard' = (heard \/ revoked)
    /\ UNCHANGED <<cp, rt, revoked, breach>>

\* A visitor brings the link; the router decides alone.
Visit ==
    /\ rt < Ends
    /\ (Mode = "stateless" \/ ~held)
    /\ breach' = (breach \/ heard)
    /\ UNCHANGED <<cp, rt, revoked, held, heard>>

Next == TickControlPlane \/ TickRouter \/ Revoke \/ ReadTable \/ Visit

Spec == Init /\ [][Next]_vars /\ WF_vars(ReadTable)

-----------------------------------------------------------------------------
(* Once a router has read a table built after the link was revoked, it      *)
(* never lets the link in again, whatever either clock reads.               *)
RevokedRefused == ~breach

(* A revocation reaches the router.                                         *)
RevocationArrives == revoked ~> heard
=============================================================================
