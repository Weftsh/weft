------------------------- MODULE ServiceOpsClaims -------------------------
(* What `ServiceOps` claims of the backups and restores of a service, whichever of its models is checked. *)
EXTENDS ServiceOps

\* One at a time: a backup never reads the database a restore is writing, and no two restores write it at once.
OneAtATime == Cardinality(running) <= 1
NoneReadsHalf == half => \A w \in running : kind[w] # "backup"

\* What a server is asked to run it runs once, however often its agent starts again.
RunsOnce == \A w \in Works : starts[w] <= 1

\* Once a backup or a restore was said to have failed, nothing of it runs any more.
FailedIsOver == \A w \in Works : <<w, FALSE>> \in said => w \notin running \cup fetching

\* A backup is complete only where the whole of it is in the bucket.
CompleteIsKept == \A w \in Works : records[w] = "complete" => w \in kept

\* A restore is said to be done where its folder took the place, and to have failed where the service has the data it had.
SaidAsItIs ==
    [][\A w \in Works, did \in BOOLEAN :
        StartsAnew(w) /\ <<w, did>> \in said' \ said => did = (took' = w)]_vars

\* A service said to be running, or being backed up, holds a whole database.
RunningIsWhole == status \in {"running", "backing_up", "stopped"} => ~half

\* A backup's record stands as pending only while it is the work in hand.
PendingIsInHand == \A w \in Works : records[w] = "pending" => w = work

\* The schedule begins one backup in a minute at most, whoever looks: so one, too, for all the minutes nobody looked in.
OneInAMinute == \A v, w \in Works : at[v] # 0 /\ at[v] = at[w] => v = w

\* A schedule that was changed begins nothing for a minute before the change, or the one it was made in.
CountsFromTheChange == [][\A w \in Works : at'[w] # at[w] => now > set]_vars

\* What is due is passed over only where the table lets no backup begin.
BeginsWhatIsDue == [][due <= now /\ due' > now /\ set' = set /\ CanBackUp => begun' = begun + 1]_vars

\* What is due has its turn at some point.
DueHasItsTurn == (due <= now) ~> (due > now)

\* Every step the control plane takes is one of the table's.
StepsInTable ==
    [][status' # status => \E t \in Transitions : t[1] = status /\ t[3] = status']_vars

\* A backup or a restore is over at some point, whatever becomes of the server.
WorkEnds == \A w \in Works : (work = w) ~> (work # w)
=============================================================================
