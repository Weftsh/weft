----------------------------- MODULE AuthSession -----------------------------
(***************************************************************************)
(* Preview sessions at a router (crates/domain/src/session.rs).             *)
(*                                                                         *)
(* People sign in through the control plane (which checks they are allowed) *)
(* and get a session cookie. Removing someone from the org revokes them at  *)
(* the control plane, which sends the revocation to the router over the    *)
(* agent connection, when it is up. Every request is decided by the router *)
(* alone, from what it has received, whether or not the control plane is  *)
(* reachable.                                                              *)
(*                                                                         *)
(* Mode "correct": the router checks the session and its revocations on    *)
(* every request. "cache": it remembers sessions it allowed and stops      *)
(* checking them. "failopen": while the control plane is unreachable it    *)
(* lets requests through rather than decide.                               *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    People,
    Mode

VARIABLES
    allowed,        \* people the policy allows, at the control plane
    revokedAtCp,    \* people revoked at the control plane
    revokedAtRouter,\* revocations the router has received
    sessions,       \* people holding a session cookie for the preview
    cpUp,           \* the control plane is reachable from the router
    cache,          \* (Mode "cache") people the router allowed before and no longer checks
    revokedIn,      \* requests let in for someone whose revocation the router already had
    breaches        \* requests let in without a session the router has no revocation for

vars == <<allowed, revokedAtCp, revokedAtRouter, sessions, cpUp, cache, revokedIn, breaches>>

Init ==
    /\ allowed = People
    /\ revokedAtCp = {}
    /\ revokedAtRouter = {}
    /\ sessions = {}
    /\ cpUp = TRUE
    /\ cache = {}
    /\ revokedIn = 0
    /\ breaches = 0

SignIn(p) ==
    /\ cpUp
    /\ p \in allowed
    /\ sessions' = sessions \cup {p}
    /\ UNCHANGED <<allowed, revokedAtCp, revokedAtRouter, cpUp, cache, revokedIn, breaches>>

RemoveFromOrg(p) ==
    /\ p \in allowed
    /\ allowed' = allowed \ {p}
    /\ revokedAtCp' = revokedAtCp \cup {p}
    /\ UNCHANGED <<revokedAtRouter, sessions, cpUp, cache, revokedIn, breaches>>

Propagate(p) ==
    /\ cpUp
    /\ p \in revokedAtCp \ revokedAtRouter
    /\ revokedAtRouter' = revokedAtRouter \cup {p}
    /\ UNCHANGED <<allowed, revokedAtCp, sessions, cpUp, cache, revokedIn, breaches>>

ControlPlaneDown == cpUp /\ cpUp' = FALSE /\ UNCHANGED <<allowed, revokedAtCp, revokedAtRouter, sessions, cache, revokedIn, breaches>>
ControlPlaneUp == ~cpUp /\ cpUp' = TRUE /\ UNCHANGED <<allowed, revokedAtCp, revokedAtRouter, sessions, cache, revokedIn, breaches>>

\* The router's decision about one request from p.
Decide(p) ==
    CASE Mode = "cache" -> p \in cache \/ (p \in sessions /\ p \notin revokedAtRouter)
      [] Mode = "failopen" -> ~cpUp \/ (p \in sessions /\ p \notin revokedAtRouter)
      [] OTHER -> p \in sessions /\ p \notin revokedAtRouter

\* What should have happened: a session the router has no revocation for.
Entitled(p) == p \in sessions /\ p \notin revokedAtRouter

Request(p) ==
    /\ revokedIn' = IF Decide(p) /\ p \in revokedAtRouter THEN revokedIn + 1 ELSE revokedIn
    /\ cache' = IF Mode = "cache" /\ Decide(p) THEN cache \cup {p} ELSE cache
    /\ breaches' = IF Decide(p) /\ ~Entitled(p) THEN breaches + 1 ELSE breaches
    /\ UNCHANGED <<allowed, revokedAtCp, revokedAtRouter, sessions, cpUp>>

Next ==
    \/ \E p \in People : SignIn(p) \/ RemoveFromOrg(p) \/ Propagate(p) \/ Request(p)
    \/ ControlPlaneDown \/ ControlPlaneUp

\* The model counts each kind of breach up to one: the first is what matters, and it keeps the model finite.
Bounded == breaches <= 1 /\ revokedIn <= 1

Spec ==
    /\ Init
    /\ [][Next /\ Bounded']_vars
    /\ WF_vars(ControlPlaneUp)
    /\ \A p \in People : SF_vars(Propagate(p))

-----------------------------------------------------------------------------
TypeOK ==
    /\ allowed \subseteq People
    /\ revokedAtCp \subseteq People
    /\ revokedAtRouter \subseteq revokedAtCp
    /\ sessions \subseteq People
    /\ cpUp \in BOOLEAN
    /\ revokedIn \in 0..1
    /\ breaches \in 0..1

\* A revoked person is denied on their next request once the revocation reaches the router.
RevokedDenied == revokedIn = 0

\* No request reaches an app without a policy decision, including while the control plane is unreachable:
\* nobody is let in without a session the router has no revocation for.
NoBreach == breaches = 0

\* Every revocation reaches the router.
RevocationsArrive == \A p \in People : p \in revokedAtCp ~> p \in revokedAtRouter
=============================================================================
