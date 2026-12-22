------------------------------- MODULE Uptime -------------------------------
(***************************************************************************)
(* Uptime checks of one project's production (decision 0055,               *)
(* crates/domain/src/uptime.rs, crates/application/src/uptime.rs): every   *)
(* control plane runs the loop with no lock between them. A check is made  *)
(* for the minute in progress once a plane has claimed that minute in the  *)
(* store (an insert-if-absent); its result is applied to the project's     *)
(* standing in the store with a compare-and-set, after any delay and in    *)
(* any order; a plane can crash with checks in flight, which are lost.     *)
(*                                                                         *)
(* Production is down once DownAfter checks in a row, by minute, failed,   *)
(* and up again once one succeeds; each change is one alert (an entry in   *)
(* the activity log), written in one step with the change it tells of. A   *)
(* result for a minute no newer than the newest one applied is kept as a   *)
(* check but changes nothing.                                              *)
(*                                                                         *)
(* Unclaimed = TRUE: planes check without claiming the minute, so a        *)
(* project is checked once a minute by every plane. Unordered = TRUE: a    *)
(* result is applied as it arrives, a late one included, so an old         *)
(* success can say production is up after newer checks found it down.     *)
(* Split = TRUE: the standing is moved first and the alert written after,  *)
(* as before 21 December 2026, so a plane that stops between the two, or   *)
(* whose store fails, leaves an outage nobody is told of.                  *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    Planes,      \* control planes, each running the loop
    MaxMinute,   \* minutes are 1..MaxMinute
    DownAfter,   \* failed checks in a row that make production down
    MaxCrashes,
    Unclaimed,
    Unordered,
    Split

VARIABLES
    now,       \* the minute in progress
    claimed,   \* the minutes some plane has claimed (the store)
    made,      \* every check made, <<plane, minute, result>> (history)
    flight,    \* flight[p]: the checks p has made and not yet applied, <<minute, result>>
    last,      \* the newest minute applied; 0 before any (the store)
    fails,     \* failed checks in a row, up to the newest applied (the store)
    status,    \* "up" or "down" (the store)
    alerts,    \* each change of status, in order (the activity log)
    applied,   \* the checks that changed the standing, <<minute, result>> (history)
    owed,      \* owed[p]: the alert p has yet to write of a change it made (Split alone), or "none"
    crashes

vars == <<now, claimed, made, flight, last, fails, status, alerts, applied, owed, crashes>>

Minutes == 1..MaxMinute
Results == {"ok", "fail"}

Init ==
    /\ now = 1
    /\ claimed = {}
    /\ made = {}
    /\ flight = [p \in Planes |-> {}]
    /\ last = 0
    /\ fails = 0
    /\ status = "up"
    /\ alerts = <<>>
    /\ applied = {}
    /\ owed = [p \in Planes |-> "none"]
    /\ crashes = 0

Tick ==
    /\ now < MaxMinute
    /\ now' = now + 1
    /\ UNCHANGED <<claimed, made, flight, last, fails, status, alerts, applied, owed, crashes>>

\* A plane checks the minute in progress, once, if no plane has claimed it; what the check finds is anything.
Check(p, r) ==
    /\ Unclaimed \/ now \notin claimed
    /\ \A c \in made : ~(c[1] = p /\ c[2] = now)
    /\ claimed' = claimed \cup {now}
    /\ made' = made \cup {<<p, now, r>>}
    /\ flight' = [flight EXCEPT ![p] = @ \cup {<<now, r>>}]
    /\ UNCHANGED <<now, last, fails, status, alerts, applied, owed, crashes>>

\* The compare-and-set: the standing as the store holds it now, moved by one result, with the alert of its change.
Apply(p, c) ==
    LET m == c[1]
        r == c[2]
        newer == Unordered \/ m > last
        inARow == IF r = "fail" THEN fails + 1 ELSE 0
        next == IF r = "ok" THEN "up" ELSE IF inARow >= DownAfter THEN "down" ELSE status
    IN
    /\ c \in flight[p]
    /\ owed[p] = "none"
    /\ flight' = [flight EXCEPT ![p] = @ \ {c}]
    /\ IF newer
       THEN /\ last' = IF m > last THEN m ELSE last
            /\ fails' = inARow
            /\ status' = next
            /\ alerts' = IF next # status /\ ~Split THEN Append(alerts, next) ELSE alerts
            /\ owed' = IF next # status /\ Split THEN [owed EXCEPT ![p] = next] ELSE owed
            /\ applied' = applied \cup {c}
       ELSE UNCHANGED <<last, fails, status, alerts, applied, owed>>
    /\ UNCHANGED <<now, claimed, made, crashes>>

\* Split: the alert of a change already made.
Write(p) ==
    /\ owed[p] # "none"
    /\ alerts' = Append(alerts, owed[p])
    /\ owed' = [owed EXCEPT ![p] = "none"]
    /\ UNCHANGED <<now, claimed, made, flight, last, fails, status, applied, crashes>>

\* A control plane stops with checks in flight, or an alert owed: they never arrive.
Crash(p) ==
    /\ crashes < MaxCrashes
    /\ flight[p] # {} \/ owed[p] # "none"
    /\ flight' = [flight EXCEPT ![p] = {}]
    /\ owed' = [owed EXCEPT ![p] = "none"]
    /\ crashes' = crashes + 1
    /\ UNCHANGED <<now, claimed, made, last, fails, status, alerts, applied>>

Next ==
    \/ Tick
    \/ \E p \in Planes, r \in Results : Check(p, r)
    \/ \E p \in Planes : \E c \in flight[p] : Apply(p, c)
    \/ \E p \in Planes : Write(p) \/ Crash(p)

Spec ==
    /\ Init /\ [][Next]_vars
    /\ \A p \in Planes : WF_vars(\E c \in flight[p] : Apply(p, c)) /\ WF_vars(Write(p))

-----------------------------------------------------------------------------
TypeOK ==
    /\ now \in Minutes
    /\ claimed \subseteq Minutes
    /\ made \subseteq Planes \X Minutes \X Results
    /\ \A p \in Planes : flight[p] \subseteq Minutes \X Results
    /\ last \in 0..MaxMinute
    /\ fails \in Nat
    /\ status \in {"up", "down"}
    /\ applied \subseteq Minutes \X Results
    /\ owed \in [Planes -> {"none", "up", "down"}]

\* A project is checked once a minute, however many control planes there are.
OneCheckAMinute == \A m \in Minutes : Cardinality({c \in made : c[2] = m}) <= 1

\* Alerts alternate, starting with production going down: never told twice that it went down.
AlertsAlternate == \A i \in 1..Len(alerts) : alerts[i] = IF i % 2 = 1 THEN "down" ELSE "up"

\* What the standing says, the alerts say, whichever control planes stopped on the way.
ToldWhatStands ==
    (\A p \in Planes : owed[p] = "none") => status = IF Len(alerts) = 0 THEN "up" ELSE alerts[Len(alerts)]

\* The newest DownAfter results applied, by minute.
Newest == {c \in applied : Cardinality({d \in applied : d[1] > c[1]}) < DownAfter}

\* Down says the newest check found it down; up says the newest checks did not all fail.
FollowsTheNewest ==
    /\ status = "down" => \E c \in Newest : c[1] = last /\ c[2] = "fail"
    /\ status = "up" =>
        ~(Cardinality(Newest) = DownAfter /\ \A c \in Newest : c[2] = "fail")

\* Down takes as many failed minutes as it says.
DownTakesFailedMinutes ==
    status = "down" => Cardinality({m \in Minutes : \E p \in Planes : <<p, m, "fail">> \in made}) >= DownAfter

\* Once every check in flight has been applied or lost, nothing is left waiting.
Settles == <>[](\A p \in Planes : flight[p] = {})
=============================================================================
