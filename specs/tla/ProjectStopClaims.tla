------------------------- MODULE ProjectStopClaims --------------------------
(* What `ProjectStop` claims: `old`, which only these read, holds the      *)
(* deploys asked for before anybody last said stop. ProjectStop.md says    *)
(* each in words.                                                           *)
EXTENDS ProjectStop

\* The deploys asked for since then.
since == {d \in Deploys : job[d] # "none"} \ old

\* What a server compiles or runs of the app, beside a deploy asked for since the stop.
RunsOn(s) ==
    \/ procs[s] \ since # {}
    \/ build[s].at = "builds" /\ build[s].of \notin since
    \/ cron[s] = "runs"

\* "Stopped" is said only once it is so.
StoppedIsTrue == stop.on /\ stop.waits = {} => \A s \in Servers : ~RunsOn(s)

\* Whoever says stop, the app is stopped, and no deploy asked for before it is to start it.
StopStops == [][stop'.number # stop.number => stop'.on /\ stop'.starts = "none"]_vars

\* Only a person starts the app, whose step is of no deploy, or a deploy a person asked for since anybody last said stop,
\* and then what production points at is one of those: the version that was stopped does not come back first.
StartedOnPurpose ==
    [][stop.on /\ ~stop'.on =>
        \/ deploys' = deploys
        \/ live \in since /\ job'[live] # job[live]]_vars

\* What production points at was started and stood its check: a start brings back nothing that never ran.
LiveWasStarted == [][live' # live => \E s \in Servers : build[s] = [of |-> live', at |-> "started"]]_vars

\* A deploy asked for before a stop never goes live after it, also not once the app is started again: a start brings back what
\* ran. While the app is stopped, only the deploy that is to start it goes live.
NoOtherGoesLive == [][live' # live => live' \notin old /\ (stop.on => live' = stop.starts)]_vars

\* Nor is its build handed to a server, if it still waits.
OldNotHandedOut == [][\A d \in old : job'[d] = "leased" => job[d] = "leased"]_vars

\* Its deploy ends, and says so: none waits for ever.
OldEnds == \A d \in Deploys : d \in old ~> job[d] \in {"live", "over", "failed", "refused"}

\* The deploy that is to start the app is not turned away because the app is stopped.
NotTurnedAway == \A d \in Deploys : stop.on /\ stop.starts = d => job[d] # "refused"

\* A server is waited for until its word about this very stop is there.
OwnWord ==
    [][\A s \in stop.waits : stop'.on /\ stop'.number = stop.number /\ s \notin stop'.waits
                                => word[s] = stop.number]_vars

\* A stopped app ends everywhere, and then that is said.
EndsEverywhere == stop.on ~> (~stop.on \/ \A s \in Servers : ~RunsOn(s))
SaysSo == stop.on ~> (~stop.on \/ stop.waits = {})

\* Started, it runs again where it is placed.
RunsAgain == ~stop.on ~> (stop.on \/ live \in procs[placed])

\* The newest deploy asked for while the app is stopped goes live and starts it, unless its build fails or somebody says
\* stop again.
Newest(d) == d \in since /\ \A e \in since : ~Newer(e, d)
DeployStarts == \A d \in Deploys : (stop.on /\ Newest(d)) ~> (~stop.on \/ ~Newest(d) \/ job[d] = "failed")
=============================================================================
