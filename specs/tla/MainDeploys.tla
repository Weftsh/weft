----------------------------- MODULE MainDeploys -----------------------------
(***************************************************************************)
(* What happens between a push to main and weft.sh: CI (ci.yml), the build *)
(* of what is deployed (deploy-build.yml) and the deploy (deploy.yml),     *)
(* which all go on while others push (decision 0215).                      *)
(*                                                                         *)
(* A push starts CI and the build of its newest commit, which take any     *)
(* time and end in any order; CI passes or fails, and a build may fail of  *)
(* itself. A Deploy run starts whenever a CI run ends, whatever its        *)
(* verdict, also one that was cancelled before it began. When CI passed,   *)
(* it waits for the commit's build (find-build.sh), and puts it live       *)
(* unless a newer commit is live already (not-older.sh). Otherwise it has  *)
(* nothing to deploy.                                                      *)
(*                                                                         *)
(* Runs queue in what GitHub calls a concurrency group: one is going and   *)
(* one waits. One that comes takes the place of the one that waits, which  *)
(* is cancelled; with cancel-in-progress it ends the one going too.        *)
(* A run here waits a moment also when none is going.                      *)
(*                                                                         *)
(* Pushes go on for ever, or stop for good at any moment. Commits are      *)
(* numbered from the oldest that still matters: one whose runs have ended  *)
(* is forgotten when it is live or older than what is live, when CI        *)
(* refused it, or when CI passed on a newer one, and the rest move down by *)
(* one. So any number of pushes may come before a deploy ends.             *)
(*                                                                         *)
(* GitHub starts the CI runs of two pushes in any order, so an older       *)
(* push's run may take the place of the newest one's, and so may its       *)
(* Deploy run when its CI ends last (decision 2195). The job of            *)
(* main-again.yml (tools/factory/main_again.py), one at a time, asks for   *)
(* what was lost. A first attempt of CI that failed wakes it, and so does  *)
(* a run of either queue that was cancelled. One that is asked for while   *)
(* it is at work may wake none, so one that starts goes by what it finds   *)
(* on main, whatever woke it: it asks for the newest commit's CI run again *)
(* when that was cancelled as it waited, or failed at its first attempt,   *)
(* and for the deploy of the newest commit CI passed on when that was      *)
(* cancelled as it waited. Whether GitHub tells anybody of the end of a    *)
(* run which a workflow asked for is open: here it wakes nobody, and may   *)
(* start no deploy. So the job follows what it asked for until CI ended    *)
(* and the deploy began, and looks again after each request, which may     *)
(* have taken the place of a newer run that came since it looked.          *)
(*                                                                         *)
(* Variant "job" is all of that: CI on main lets the run that is going     *)
(* end; every commit's build is a group of its own; a Deploy run with      *)
(* nothing to deploy takes no place in the deploys' queue. The broken ones *)
(* each change one thing. In the queues: with "cancels" a push ends the CI *)
(* run that is going; with "builds" it ends the build that is going; with  *)
(* "queue" every Deploy run takes its place in the queue before it looks   *)
(* whether CI passed; with "supersede" a Deploy run ends the one that is   *)
(* going; with "older" the deploy does not look at what is live. In the    *)
(* job: "blind" runs any commit's failed CI again; "ids" takes the run     *)
(* that came last for the newest commit's; "leaves" does not look at CI    *)
(* again after a request; "deploys" asks for no deploy that was cancelled; *)
(* "early" does not wait until the deploy it asked for began; "silent"     *)
(* leaves the deploy to GitHub. "before" is the job as it was until        *)
(* decision 2195: only a failure wakes it, it goes by the run that came    *)
(* last, and starts a deploy only after a run it asked for.                *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Commits,    \* how many commits matter at once, at most
    MaxAgain,   \* how often a person runs CI on a commit again, at most
    Variant     \* "job", or one of the broken ones above

VARIABLES
    pushed,     \* the newest commit of main
    stopped,    \* nobody pushes any more
    comes,      \* the commits whose CI run GitHub has not started yet
    last,       \* the commit whose CI run came last, where a variant goes by it, or 0
    ciGoing,    \* the commit whose CI run is going, or 0
    ciWaits,    \* the commit whose CI run waits, or 0
    passed,     \* passed[c]: a CI run passed on c
    build,      \* build[c]: "none", "building", "built", "failed", or "cancelled" by a push
    deploying,  \* the commit whose Deploy run is going, or 0
    waits,      \* the commit whose Deploy run waits, or 0
    quiet,      \* its end wakes no job: it came of what a job asked for
    dropped,    \* the newest commit CI passed on, if its Deploy run was cancelled while it waited
    live,       \* the commit weft.sh runs, 0 one from before those that matter
    again,      \* how often a person ran CI again
    cut,        \* a push ended a CI run that was going
    wentBack,   \* weft.sh went from a commit to an older one
    owed,       \* one commit CI passed, any, until it or a newer one is live; or 0
    called,     \* a job of main-again.yml waits
    red,        \* the newest commit, if its CI run failed at its first attempt
    lost,       \* the newest commit, if its CI run was cancelled while it waited
    job,        \* "idle", "asks" for the CI run of `on` again, "deploys" `on`, or "follows" what it asked for
    on,         \* the commit it is about to ask something for, or 0
    mine,       \* the commits whose CI run this job asked for
    tried,      \* the newest commit, if its CI run was asked for again, by anybody
    blindly     \* the job ran a commit's CI again although a newer one had a run as it looked

ci == <<comes, last, ciGoing, ciWaits, passed>>
deploys == <<deploying, waits, quiet, dropped>>
atWork == <<job, on, mine, blindly>>
jobs == <<called, red, lost, tried, atWork>>
vars == <<pushed, stopped, ci, build, deploys, live, again, cut, wentBack, owed, jobs>>

ByRun == Variant \in {"ids", "before"}

All == 1..Commits
OrNone == 0..Commits

TypeOK ==
    /\ pushed \in OrNone /\ stopped \in BOOLEAN
    /\ comes \subseteq All /\ last \in OrNone
    /\ ciGoing \in OrNone /\ ciWaits \in OrNone /\ passed \in [All -> BOOLEAN]
    /\ build \in [All -> {"none", "building", "built", "failed", "cancelled"}]
    /\ deploying \in OrNone /\ waits \in OrNone /\ quiet \in BOOLEAN /\ dropped \subseteq All
    /\ live \in 0..pushed /\ again \in 0..MaxAgain
    /\ cut \in BOOLEAN /\ wentBack \in BOOLEAN
    /\ owed \in OrNone
    /\ called \in BOOLEAN /\ red \subseteq All /\ lost \subseteq All
    /\ job \in {"idle", "asks", "deploys", "follows"} /\ on \in OrNone
    /\ mine \subseteq All /\ tried \subseteq All /\ blindly \in BOOLEAN

Init ==
    /\ pushed = 0 /\ stopped = FALSE
    /\ comes = {} /\ last = 0 /\ ciGoing = 0 /\ ciWaits = 0 /\ passed = [c \in All |-> FALSE]
    /\ build = [c \in All |-> "none"]
    /\ deploying = 0 /\ waits = 0 /\ quiet = FALSE /\ dropped = {}
    /\ live = 0 /\ again = 0
    /\ cut = FALSE /\ wentBack = FALSE
    /\ owed = 0
    /\ called = FALSE /\ red = {} /\ lost = {} /\ tried = {}
    /\ job = "idle" /\ on = 0 /\ mine = {} /\ blindly = FALSE

Max(S) == IF S = {} THEN 0 ELSE CHOOSE c \in S : \A d \in S : d <= c

\* The newest commit that has a CI run, by main's history, and the newest that CI passed on.
Newest == Max((1..pushed) \ comes)
NewestPassed == Max({c \in All : passed[c]})

\* The commits whose lost or failed CI run the variant's job may look at.
Looked == IF Variant = "blind" THEN All ELSE {Newest, last}

\* The Deploy run of a commit comes to the deploys' queue, or none does (0): the one that waited is cancelled.
Deploys(c, silently) ==
    /\ waits' = IF c = 0 THEN waits ELSE c
    /\ quiet' = IF c = 0 THEN quiet ELSE silently
    /\ dropped' = (dropped \cup IF c = 0 THEN {} ELSE {waits}) \cap ({NewestPassed'} \ {0, c})

\* Whether the end of a run that was cancelled while it waited starts a job.
Wakes(run, silently) == run # 0 /\ ~silently /\ Variant # "before"
DeployWakes(c) == c # 0 /\ Wakes(waits, quiet)

\* What comes to the deploys' queue when a CI run ends: with nothing to deploy, a Deploy run takes no place there.
Ended(c, good) == IF good \/ Variant = "queue" THEN c ELSE 0

\* A CI run comes to CI's queue: the one that waited is cancelled, which ends it too.
Queue(c, asked) ==
    LET then == Ended(ciWaits, FALSE) IN
    /\ ciWaits' = c
    /\ lost' = (lost \cup {ciWaits}) \cap (Looked' \ {0, c})
    /\ red' = red \cap (Looked' \ {c})
    /\ tried' = (tried \cup IF asked THEN {c} ELSE {}) \cap Looked'
    /\ Deploys(then, FALSE)
    /\ called' = (called \/ Wakes(ciWaits, ciWaits \in mine) \/ DeployWakes(then))

Push ==
    /\ ~stopped /\ pushed < Commits
    /\ pushed' = pushed + 1
    /\ comes' = comes \cup {pushed + 1}
    /\ build' = [c \in All |->
        IF c = pushed + 1 THEN "building"
        ELSE IF Variant = "builds" /\ build[c] = "building" THEN "cancelled"
        ELSE build[c]]
    /\ UNCHANGED <<stopped, last, ciGoing, ciWaits, passed, deploys, live, again, cut, wentBack, owed, jobs>>

\* GitHub starts the CI run of a push: of any that has none yet, not of the oldest first.
Comes(c) ==
    /\ c \in comes /\ comes' = comes \ {c}
    /\ last' = IF ByRun THEN c ELSE 0
    /\ UNCHANGED <<pushed, passed>>
    /\ Queue(c, FALSE)
    /\ ciGoing' = IF Variant = "cancels" THEN 0 ELSE ciGoing
    /\ cut' = (cut \/ (Variant = "cancels" /\ ciGoing # 0))
    /\ UNCHANGED <<stopped, build, deploying, live, again, wentBack, owed, atWork>>

\* The CI run of a commit that had one comes to the queue again.
Rerun(c) ==
    /\ UNCHANGED <<pushed, comes, last, passed>>
    /\ Queue(c, TRUE)

Stop ==
    /\ ~stopped /\ stopped' = TRUE
    /\ UNCHANGED <<pushed, ci, build, deploys, live, again, cut, wentBack, owed, jobs>>

\* A person runs the CI run of a commit again, which comes to the same queue, and may end otherwise than it did.
Again(c) ==
    /\ again < MaxAgain /\ c <= pushed /\ c \notin {ciGoing, ciWaits} \cup comes
    /\ again' = again + 1
    /\ Rerun(c)
    /\ UNCHANGED <<stopped, ciGoing, build, deploying, live, cut, wentBack, owed, atWork>>

StartCi ==
    /\ ciGoing = 0 /\ ciWaits # 0
    /\ ciGoing' = ciWaits /\ ciWaits' = 0
    /\ UNCHANGED <<pushed, stopped, comes, last, passed, build, deploys, live, again, cut, wentBack, owed, jobs>>

EndCi ==
    /\ ciGoing # 0
    /\ ciGoing' = 0
    /\ \E good \in BOOLEAN, starts \in IF ciGoing \in mine THEN BOOLEAN ELSE {TRUE} :
        LET then == IF starts THEN Ended(ciGoing, good) ELSE 0
            fails == ~good /\ ciGoing \notin tried
        IN
        /\ passed' = [passed EXCEPT ![ciGoing] = @ \/ good]
        /\ Deploys(then, ciGoing \in mine)
        /\ red' = IF fails THEN red \cup ({ciGoing} \cap Looked) ELSE red
        /\ called' = (called \/ fails \/ DeployWakes(then))
        /\ owed' \in IF good /\ owed = 0 /\ ciGoing > live THEN {0, ciGoing} ELSE {owed}
    /\ UNCHANGED <<pushed, stopped, comes, last, ciWaits, build, deploying, live, again, cut, wentBack, atWork, tried, lost>>

EndBuild(c) ==
    /\ build[c] = "building"
    /\ \E end \in {"built", "failed"} : build' = [build EXCEPT ![c] = end]
    /\ UNCHANGED <<pushed, stopped, ci, deploys, live, again, cut, wentBack, owed, jobs>>

\* With "supersede" the run that is going is cancelled for the one that waits, and puts nothing live.
StartDeploy ==
    /\ deploying = 0 \/ Variant = "supersede"
    /\ waits # 0
    /\ deploying' = waits /\ waits' = 0 /\ quiet' = FALSE
    /\ UNCHANGED <<pushed, stopped, ci, build, dropped, live, again, cut, wentBack, owed, jobs>>

\* A Deploy run ends: with nothing to deploy at once, else when the build has ended, which it puts live if there is one.
EndDeploy ==
    /\ deploying # 0
    /\ passed[deploying] => build[deploying] # "building"
    /\ deploying' = 0
    /\ live' = IF /\ passed[deploying] /\ build[deploying] = "built"
                  /\ deploying >= live \/ Variant = "older"
                  THEN deploying ELSE live
    /\ wentBack' = (wentBack \/ live' < live)
    /\ owed' = IF live' >= owed THEN 0 ELSE owed
    /\ UNCHANGED <<pushed, stopped, ci, build, waits, quiet, dropped, again, cut, jobs>>

rest == <<pushed, stopped, comes, last, ciGoing, passed, build, deploying, live, again, cut, wentBack, owed>>

\* The commit whose CI run the job asks for again, or 0. "before" takes the place of no other job's failure.
AskCi ==
    LET it == IF ByRun THEN last ELSE Newest IN
    IF job = "follows" /\ Variant = "leaves" THEN 0
    ELSE IF it \in lost /\ (Variant = "before" => job = "follows") THEN it
    ELSE IF Variant = "blind" THEN Max(red)
    ELSE IF it \in red THEN it ELSE 0

\* The commit to deploy, or 0: the newest CI passed on, if its Deploy run was cancelled while it waited, or if none came
\* after a run the job asked for.
Undeployed ==
    LET d == NewestPassed IN
    IF /\ d \notin {0, deploying, waits} /\ live < d /\ build[d] # "failed"
       /\ Variant # "silent"
       /\ \/ d \in dropped /\ Variant \notin {"deploys", "before"}
          \/ \E c \in mine : passed[c]
    THEN d ELSE 0

\* One look at main, by a job that starts or by one that follows what it asked for: the next request, or the job's end.
JobLooks ==
    /\ (job = "idle" /\ called) \/ job = "follows"
    /\ called' = (called /\ job # "idle")
    /\ IF AskCi # 0
       THEN /\ job' = "asks" /\ on' = AskCi /\ mine' = mine
            /\ blindly' = (blindly \/ AskCi # Newest)
       ELSE /\ mine \cap {ciGoing, ciWaits} = {}
            /\ blindly' = blindly
            /\ IF Undeployed # 0
               THEN job' = "deploys" /\ on' = Undeployed /\ mine' = mine
               ELSE /\ job = "follows" /\ Variant # "early" => waits \notin {NewestPassed} \ {0}
                    /\ job' = "idle" /\ on' = 0 /\ mine' = {}
    /\ UNCHANGED <<rest, ciWaits, waits, quiet, dropped, red, lost, tried>>

\* Pushes may have come since it looked. GitHub refuses when the run is under way: a person was first.
JobAsks ==
    /\ job = "asks" /\ job' = "follows" /\ on' = 0 /\ mine' = mine \cup {on}
    /\ IF on \in {ciGoing, ciWaits}
       THEN UNCHANGED <<pushed, comes, last, passed, ciWaits, waits, quiet, dropped, called, red, lost, tried>>
       ELSE Rerun(on)
    /\ UNCHANGED <<stopped, ciGoing, build, deploying, live, again, cut, wentBack, owed, blindly>>

\* It may take the place of a newer commit's deploy that came since it looked, and looks again.
JobDeploys ==
    /\ job = "deploys" /\ job' = "follows" /\ on' = 0
    /\ UNCHANGED <<rest, ciWaits, red, lost, mine, blindly, tried>>
    /\ Deploys(on, TRUE)
    /\ called' = (called \/ DeployWakes(on))

Job == JobLooks \/ JobAsks \/ JobDeploys

\* A commit matters no more, whichever it is: nothing of it runs or waits, nobody waits for it to be live, and it is not
\* live, unless it is the oldest. If CI passed on it, it or a newer one is live, or it was not red and CI passed on a
\* newer one, which then says all it did. So pushes never have to wait for a deploy, and a queue in which newer commits
\* keep a deploy from ending is caught (must-fail-supersede). The commits after it move down by one. The newest one
\* matters as long as an older one's run may come, or a job may ask whether there is a newer one.
Forget(c) ==
    /\ c <= pushed /\ c \notin {ciGoing, ciWaits, deploying, waits, owed} \cup comes /\ build[c] # "building"
    /\ c \notin {on} \cup mine \cup dropped
    /\ c = pushed => comes = {} /\ lost = {} /\ red = {} /\ job = "idle"
    /\ live = c => c = 1
    /\ passed[c] => \/ live >= c
                    \/ build[c] # "failed" /\ \E d \in (c + 1)..pushed : passed[d]
    /\ LET Down(d) == IF d < c THEN d ELSE d - 1
           Moved(S) == {Down(d) : d \in S \ {c}}
       IN
        /\ pushed' = pushed - 1
        /\ comes' = Moved(comes) /\ last' = Down(last)
        /\ ciGoing' = Down(ciGoing) /\ ciWaits' = Down(ciWaits)
        /\ deploying' = Down(deploying) /\ waits' = Down(waits)
        /\ live' = Down(live) /\ owed' = Down(owed)
        /\ dropped' = Moved(dropped) /\ red' = Moved(red) /\ lost' = Moved(lost) /\ on' = Down(on)
        /\ mine' = Moved(mine) /\ tried' = Moved(tried)
    /\ passed' = [d \in All |-> IF d < c THEN passed[d] ELSE IF d < Commits THEN passed[d + 1] ELSE FALSE]
    /\ build' = [d \in All |-> IF d < c THEN build[d] ELSE IF d < Commits THEN build[d + 1] ELSE "none"]
    /\ UNCHANGED <<stopped, quiet, again, cut, wentBack, called, job, blindly>>

Next ==
    \/ Push \/ Stop \/ StartCi \/ EndCi \/ StartDeploy \/ EndDeploy
    \/ Job
    \/ \E c \in All : Comes(c) \/ Again(c) \/ EndBuild(c) \/ Forget(c)

\* What was started ends, and what waits starts. Whether anyone pushes, or stops, is open.
Fairness ==
    /\ WF_vars(StartCi) /\ WF_vars(EndCi) /\ WF_vars(StartDeploy) /\ WF_vars(EndDeploy)
    /\ WF_vars(Job)
    /\ \A c \in All : WF_vars(Comes(c)) /\ WF_vars(EndBuild(c))

Spec == Init /\ [][Next]_vars /\ Fairness

(***************************************************************************)
(* What must never happen.                                                 *)
(***************************************************************************)

\* weft.sh runs only a commit that CI passed and that was built.
RunsWhatPassed == live # 0 => passed[live] /\ build[live] = "built"

\* weft.sh never goes back to an older commit.
NeverBack == ~wentBack

\* On main, no push ends a CI run that has started.
StartedCiEnds == ~cut

\* Only a run that will deploy takes a place among the deploys.
WaitsToDeploy == waits # 0 => passed[waits]

\* The job runs no commit's CI again when a newer one had a run as it looked: that one answers for both.
NewerRunAnswers == ~blindly

(***************************************************************************)
(* What must happen in the end.                                            *)
(***************************************************************************)

\* The build of this commit, or of a newer one CI passed, failed of itself: the Deploy run is red and says so. Until a
\* commit after it is live, nothing is promised. A build that a push cancelled is no such excuse.
Red(c) == \E d \in c..Commits : passed[d] /\ build[d] = "failed"

\* Once CI passed on a commit, whichever it is, that one or a newer one goes live, also while pushes go on for ever.
PassedGoesLive == []<>(owed = 0 \/ Red(owed))

\* When pushes stop, the newest commit CI passed is live, and stays.
NewestIsLive == <>[](stopped => \A c \in All : passed[c] => live >= c \/ Red(c))

\* When pushes stop, the newest one's CI run has ended: it did not stay cancelled.
NewestIsChecked == <>[](stopped => comes = {} /\ pushed \notin lost \cup ({ciGoing, ciWaits} \ {0}))
=============================================================================
