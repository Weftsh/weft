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
(* one waits. A newer one takes the place of the one that waits, which is  *)
(* cancelled; with cancel-in-progress it ends the one that is going too.   *)
(* A run here waits a moment also when none is going.                      *)
(*                                                                         *)
(* Pushes go on for ever, or stop for good at any moment. Commits are      *)
(* numbered from the oldest that still matters: one whose runs have ended  *)
(* is forgotten when it is live or older than what is live, when CI        *)
(* refused it, or when CI passed on a newer one, and the rest move down by *)
(* one. So any number of pushes may come before a deploy ends.             *)
(*                                                                         *)
(* Variant "safe": CI on main lets the run that is going end, and keeps    *)
(* the newest push waiting; every commit's build is a group of its own;    *)
(* a Deploy run with nothing to deploy takes no place in the deploys'      *)
(* queue. The broken ones each change one thing: with "cancels" a push     *)
(* ends the CI run that is going; with "builds" it ends the build that is  *)
(* going; with "queue" every Deploy run takes its place in the queue       *)
(* before it looks whether CI passed; with "supersede" a Deploy run ends   *)
(* the one that is going; with "older" the deploy does not look at what is *)
(* live.                                                                   *)
(*                                                                         *)
(* Variant "job" is "safe" with the job of main-again.yml (decision 0267,  *)
(* tools/factory/main_again.py), one at a time. When a commit's CI run     *)
(* fails at its first attempt, the job looks whether that commit is the    *)
(* newest, and asks for the run again, which may take the place of a newer *)
(* run that came after the look. So it looks again after each request, and *)
(* asks for the newest run when that was cancelled. When what it asked for *)
(* has ended, it starts the deploy of the newest commit CI passed on, if   *)
(* there is none: whether GitHub starts one for a run that a workflow      *)
(* asked for is open here. The broken ones: "blind" does not look whether  *)
(* the commit is the newest, "leaves" does not ask for a newer run it      *)
(* cancelled, "silent" leaves the deploy to GitHub.                        *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Commits,    \* how many commits matter at once, at most
    MaxAgain,   \* how often a person runs CI on a commit again, at most
    Variant     \* "safe", or one of the broken ones above

VARIABLES
    pushed,     \* the newest commit of main
    stopped,    \* nobody pushes any more
    ciGoing,    \* the commit whose CI run is going, or 0
    ciWaits,    \* the commit whose CI run waits, or 0
    passed,     \* passed[c]: a CI run passed on c
    build,      \* build[c]: "none", "building", "built", "failed", or "cancelled" by a push
    deploying,  \* the commit whose Deploy run is going, or 0
    waits,      \* the commit whose Deploy run waits, or 0
    live,       \* the commit weft.sh runs, 0 one from before those that matter
    again,      \* how often a person ran CI again
    cut,        \* a push ended a CI run that was going
    wentBack,   \* weft.sh went from a commit to an older one
    owed,       \* one commit CI passed, any, until it or a newer one is live; or 0
    red,        \* the commit whose CI run failed at its first attempt and which the job has not looked at, or 0
    job,        \* "idle", "asks" for the CI run of `on` again, "deploys" `on`, or "follows" what it asked for
    on,         \* the commit it is about to ask something for, or 0
    mine,       \* the commits whose CI run this job asked for
    tried,      \* the commits whose CI run was asked for again, by anybody
    lost,       \* the CI run of the newest commit was cancelled while it waited
    blindly     \* the job ran a commit's CI again although a newer one had a run as it looked

ci == <<ciGoing, ciWaits, passed>>
deploys == <<deploying, waits>>
atWork == <<job, on, mine, blindly>>
jobs == <<red, atWork, tried, lost>>
vars == <<pushed, stopped, ci, build, deploys, live, again, cut, wentBack, owed, jobs>>

HasJob == Variant \in {"job", "blind", "leaves", "silent"}

All == 1..Commits
OrNone == 0..Commits

TypeOK ==
    /\ pushed \in OrNone /\ stopped \in BOOLEAN
    /\ ciGoing \in OrNone /\ ciWaits \in OrNone /\ passed \in [All -> BOOLEAN]
    /\ build \in [All -> {"none", "building", "built", "failed", "cancelled"}]
    /\ deploying \in OrNone /\ waits \in OrNone
    /\ live \in 0..pushed /\ again \in 0..MaxAgain
    /\ cut \in BOOLEAN /\ wentBack \in BOOLEAN
    /\ owed \in OrNone
    /\ red \in OrNone /\ job \in {"idle", "asks", "deploys", "follows"} /\ on \in OrNone
    /\ mine \subseteq All /\ tried \subseteq All /\ lost \in BOOLEAN /\ blindly \in BOOLEAN

Init ==
    /\ pushed = 0 /\ stopped = FALSE
    /\ ciGoing = 0 /\ ciWaits = 0 /\ passed = [c \in All |-> FALSE]
    /\ build = [c \in All |-> "none"]
    /\ deploying = 0 /\ waits = 0
    /\ live = 0 /\ again = 0
    /\ cut = FALSE /\ wentBack = FALSE
    /\ owed = 0
    /\ red = 0 /\ job = "idle" /\ on = 0 /\ mine = {} /\ tried = {} /\ lost = FALSE /\ blindly = FALSE

\* The Deploy run of a CI run that ended comes to the deploys' queue, or, with nothing to deploy, takes no place there.
Ended(c, good) == waits' = IF good \/ Variant = "queue" THEN c ELSE waits

\* A CI run comes to CI's queue: the one that waited is cancelled, which ends it too.
Queue(c) ==
    /\ ciWaits' = c
    /\ IF ciWaits # 0 THEN Ended(ciWaits, FALSE) ELSE UNCHANGED waits

Push ==
    /\ ~stopped /\ pushed < Commits
    /\ pushed' = pushed + 1
    /\ Queue(pushed + 1)
    /\ ciGoing' = IF Variant = "cancels" THEN 0 ELSE ciGoing
    /\ cut' = (cut \/ (Variant = "cancels" /\ ciGoing # 0))
    /\ build' = [c \in All |->
        IF c = pushed + 1 THEN "building"
        ELSE IF Variant = "builds" /\ build[c] = "building" THEN "cancelled"
        ELSE build[c]]
    /\ lost' = FALSE
    /\ UNCHANGED <<stopped, passed, deploying, live, again, wentBack, owed, red, atWork, tried>>

\* The CI run of a commit that had one comes to the queue again.
Rerun(c) ==
    /\ Queue(c)
    /\ tried' = IF HasJob THEN tried \cup {c} ELSE tried
    /\ lost' = (HasJob /\ c # pushed /\ (lost \/ ciWaits = pushed))

Stop ==
    /\ ~stopped /\ stopped' = TRUE
    /\ UNCHANGED <<pushed, ci, build, deploys, live, again, cut, wentBack, owed, jobs>>

\* A person runs the CI run of a commit again, which comes to the same queue, and may end otherwise than it did.
Again(c) ==
    /\ again < MaxAgain /\ c <= pushed /\ c \notin {ciGoing, ciWaits}
    /\ again' = again + 1
    /\ Rerun(c)
    /\ UNCHANGED <<pushed, stopped, ciGoing, passed, build, deploying, live, cut, wentBack, owed, red, atWork>>

StartCi ==
    /\ ciGoing = 0 /\ ciWaits # 0
    /\ ciGoing' = ciWaits /\ ciWaits' = 0
    /\ UNCHANGED <<pushed, stopped, passed, build, deploys, live, again, cut, wentBack, owed, jobs>>

EndCi ==
    /\ ciGoing # 0
    /\ ciGoing' = 0
    /\ \E good \in BOOLEAN :
        /\ passed' = [passed EXCEPT ![ciGoing] = @ \/ good]
        /\ \E starts \in IF ciGoing \in mine THEN BOOLEAN ELSE {TRUE} : Ended(ciGoing, good /\ starts)
        /\ red' = IF HasJob /\ ~good /\ ciGoing \notin tried THEN ciGoing ELSE red
        /\ owed' \in IF good /\ owed = 0 /\ ciGoing > live THEN {0, ciGoing} ELSE {owed}
    /\ UNCHANGED <<pushed, stopped, ciWaits, build, deploying, live, again, cut, wentBack, atWork, tried, lost>>

EndBuild(c) ==
    /\ build[c] = "building"
    /\ \E end \in {"built", "failed"} : build' = [build EXCEPT ![c] = end]
    /\ UNCHANGED <<pushed, stopped, ci, deploys, live, again, cut, wentBack, owed, jobs>>

\* With "supersede" the run that is going is cancelled for the one that waits, and puts nothing live.
StartDeploy ==
    /\ deploying = 0 \/ Variant = "supersede"
    /\ waits # 0
    /\ deploying' = waits /\ waits' = 0
    /\ UNCHANGED <<pushed, stopped, ci, build, live, again, cut, wentBack, owed, jobs>>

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
    /\ UNCHANGED <<pushed, stopped, ci, build, waits, again, cut, jobs>>

rest == <<pushed, stopped, ciGoing, passed, build, deploying, live, again, cut, wentBack, owed>>

\* A job starts for the first attempt that failed, and goes on only for the newest commit, not run again by anybody.
JobLooks ==
    /\ job = "idle" /\ red # 0
    /\ red' = 0
    /\ IF red \notin tried /\ (red = pushed \/ Variant = "blind")
       THEN job' = "asks" /\ on' = red /\ blindly' = (blindly \/ red # pushed)
       ELSE UNCHANGED <<job, on, blindly>>
    /\ UNCHANGED <<rest, ciWaits, waits, mine, tried, lost>>

\* Pushes may have come since it looked. GitHub refuses when the run is under way: a person was first, and the job ends.
JobAsks ==
    /\ job = "asks" /\ on' = 0
    /\ IF on \in {ciGoing, ciWaits}
       THEN job' = "idle" /\ mine' = {} /\ UNCHANGED <<ciWaits, waits, tried, lost>>
       ELSE job' = "follows" /\ mine' = mine \cup {on} /\ Rerun(on)
    /\ UNCHANGED <<rest, red, blindly>>

\* The commit to deploy: the newest CI passed on, if one the job asked for passed and nothing deployed that newest one.
Undeployed == {d \in All :
    /\ passed[d] /\ \A e \in (d + 1)..Commits : ~passed[e]
    /\ \E c \in mine : passed[c]
    /\ d \notin {deploying, waits} /\ live < d /\ build[d] # "failed"}

JobFollows ==
    /\ job = "follows"
    /\ \/ /\ lost /\ Variant # "leaves"
          /\ job' = "asks" /\ on' = pushed /\ mine' = mine
       \/ /\ ~lost \/ Variant = "leaves"
          /\ mine \cap {ciGoing, ciWaits} = {}
          /\ IF Undeployed = {} \/ Variant = "silent"
             THEN job' = "idle" /\ on' = 0 /\ mine' = {}
             ELSE job' = "deploys" /\ on' \in Undeployed /\ mine' = mine
    /\ UNCHANGED <<rest, ciWaits, waits, red, blindly, tried, lost>>

\* It may take the place of a newer commit's deploy that came since it looked, and looks again.
JobDeploys ==
    /\ job = "deploys"
    /\ waits' = on /\ job' = "follows" /\ on' = 0
    /\ UNCHANGED <<rest, ciWaits, red, mine, blindly, tried, lost>>

Job == JobLooks \/ JobAsks \/ JobFollows \/ JobDeploys

\* A commit matters no more, whichever it is: nothing of it runs or waits, nobody waits for it to be live, and it is not
\* live, unless it is the oldest. If CI passed on it, it or a newer one is live, or it was not red and CI passed on a
\* newer one, which then says all it did. So pushes never have to wait for a deploy, and a queue in which newer commits
\* keep a deploy from ending is caught (must-fail-supersede). The commits after it move down by one. The newest one
\* matters as long as its run is lost or a job may ask whether there is a newer one.
Forget(c) ==
    /\ c <= pushed /\ c \notin {ciGoing, ciWaits, deploying, waits, owed} /\ build[c] # "building"
    /\ c \notin {red, on} \cup mine /\ (c = pushed => ~lost /\ red = 0 /\ job = "idle")
    /\ live = c => c = 1
    /\ passed[c] => \/ live >= c
                    \/ build[c] # "failed" /\ \E d \in (c + 1)..pushed : passed[d]
    /\ LET Down(d) == IF d < c THEN d ELSE d - 1 IN
        /\ pushed' = pushed - 1
        /\ ciGoing' = Down(ciGoing) /\ ciWaits' = Down(ciWaits)
        /\ deploying' = Down(deploying) /\ waits' = Down(waits)
        /\ live' = Down(live) /\ owed' = Down(owed)
        /\ red' = Down(red) /\ on' = Down(on)
        /\ mine' = {Down(d) : d \in mine} /\ tried' = {Down(d) : d \in tried \ {c}}
    /\ passed' = [d \in All |-> IF d < c THEN passed[d] ELSE IF d < Commits THEN passed[d + 1] ELSE FALSE]
    /\ build' = [d \in All |-> IF d < c THEN build[d] ELSE IF d < Commits THEN build[d + 1] ELSE "none"]
    /\ UNCHANGED <<stopped, again, cut, wentBack, job, lost, blindly>>

Next ==
    \/ Push \/ Stop \/ StartCi \/ EndCi \/ StartDeploy \/ EndDeploy
    \/ Job
    \/ \E c \in All : Again(c) \/ EndBuild(c) \/ Forget(c)

\* What was started ends, and what waits starts. Whether anyone pushes, or stops, is open.
Fairness ==
    /\ WF_vars(StartCi) /\ WF_vars(EndCi) /\ WF_vars(StartDeploy) /\ WF_vars(EndDeploy)
    /\ WF_vars(Job)
    /\ \A c \in All : WF_vars(EndBuild(c))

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
NewestIsChecked == <>[](stopped => ~lost /\ pushed \notin {ciGoing, ciWaits} \ {0})
=============================================================================
