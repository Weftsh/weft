-------------------------- MODULE MembershipRefresh --------------------------
(***************************************************************************)
(* GitHub organisation and team membership, read again on a session        *)
(* refresh (decision 0072; crates/domain/src/account.rs).                  *)
(*                                                                         *)
(* A person signs in with GitHub, which lists their organisations; the     *)
(* control plane keeps that with their session (12 hours, never extended:  *)
(* a refresh signs in again). A router that has no current grant for a     *)
(* browser sends it to the control plane, which checks the project's       *)
(* policy against the organisations its session holds and signs a grant;   *)
(* the router then lets requests in on the grant alone, with no call out.  *)
(* GitHub may drop someone from the organisation at any time and tells     *)
(* nobody. The PRD: someone removed from the org loses access within one   *)
(* refresh window.                                                         *)
(*                                                                         *)
(* Mode "correct": a grant runs out one window after GitHub was read, and  *)
(* the control plane signs none from a session read longer ago than that:  *)
(* the browser goes through GitHub again first. "session": a grant runs    *)
(* out with the session, as before this decision. "stale": each grant runs *)
(* out a window after it is signed, but from whatever the session read.    *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    People,
    Window,         \* the refresh window
    SessionLength,  \* how long a session lasts, from the moment GitHub was read
    MaxTime,        \* where the model's clock stops
    Mode

VARIABLES
    now,
    inOrg,          \* inOrg[p]: GitHub's truth, which nobody is told of
    leftAt,         \* leftAt[p]: when p last left the organisation
    session,        \* session[p]: at the control plane, when GitHub was read and whether p was in the org then
    grant,          \* grant[p]: at the router, whether it names the org and when it runs out
    late            \* requests let in for someone who left the org a whole window before

vars == <<now, inOrg, leftAt, session, grant, late>>

NoSession == [has |-> FALSE, read |-> 0, seen |-> FALSE]
NoGrant == [has |-> FALSE, member |-> FALSE, expires |-> 0]

Init ==
    /\ now = 0
    /\ inOrg = [p \in People |-> TRUE]
    /\ leftAt = [p \in People |-> 0]
    /\ session = [p \in People |-> NoSession]
    /\ grant = [p \in People |-> NoGrant]
    /\ late = 0

Tick ==
    /\ now < MaxTime
    /\ now' = now + 1
    /\ UNCHANGED <<inOrg, leftAt, session, grant, late>>

Leave(p) ==
    /\ inOrg[p]
    /\ inOrg' = [inOrg EXCEPT ![p] = FALSE]
    /\ leftAt' = [leftAt EXCEPT ![p] = now]
    /\ UNCHANGED <<now, session, grant, late>>

Join(p) ==
    /\ ~inOrg[p]
    /\ inOrg' = [inOrg EXCEPT ![p] = TRUE]
    /\ UNCHANGED <<now, leftAt, session, grant, late>>

\* Through GitHub: a first sign-in, or a refresh. GitHub says now whether p is in the org.
SignIn(p) ==
    /\ session' = [session EXCEPT ![p] = [has |-> TRUE, read |-> now, seen |-> inOrg[p]]]
    /\ UNCHANGED <<now, inOrg, leftAt, grant, late>>

Live(p) == session[p].has /\ now < session[p].read + SessionLength
Fresh(p) == Live(p) /\ now < session[p].read + Window

\* The router sent p's browser to sign in; the control plane signs a grant if the policy (org members) allows.
SignGrant(p) ==
    /\ IF Mode = "correct" THEN Fresh(p) ELSE Live(p)
    /\ session[p].seen
    /\ grant' = [grant EXCEPT ![p] = [has |-> TRUE, member |-> session[p].seen,
                    expires |-> CASE Mode = "correct" -> session[p].read + Window
                                  [] Mode = "stale" -> now + Window
                                  [] OTHER -> session[p].read + SessionLength]]
    /\ UNCHANGED <<now, inOrg, leftAt, session, late>>

\* The router decides alone, from the grant: current, and naming the org the policy allows.
LetIn(p) == grant[p].has /\ now < grant[p].expires /\ grant[p].member

Request(p) ==
    /\ late' = IF LetIn(p) /\ ~inOrg[p] /\ now >= leftAt[p] + Window THEN late + 1 ELSE late
    /\ UNCHANGED <<now, inOrg, leftAt, session, grant>>

Next ==
    \/ Tick
    \/ \E p \in People : Leave(p) \/ Join(p) \/ SignIn(p) \/ SignGrant(p) \/ Request(p)

\* The first late request is what matters, and counting to one keeps the model finite.
Bounded == late <= 1

Spec == Init /\ [][Next /\ Bounded']_vars

-----------------------------------------------------------------------------
TypeOK ==
    /\ now \in 0..MaxTime
    /\ inOrg \in [People -> BOOLEAN]
    /\ leftAt \in [People -> 0..MaxTime]
    /\ \A p \in People : session[p].read \in 0..MaxTime /\ grant[p].expires \in 0..(MaxTime + SessionLength)
    /\ late \in 0..1

\* Someone removed from the org is let in no more once a refresh window has passed since.
LeftWithinWindow == late = 0
=============================================================================
