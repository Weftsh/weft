----------------------------- MODULE ProjectStop -----------------------------
(***************************************************************************)
(* A team stops an app and starts it again (decision 1829, epic #1828).    *)
(*                                                                         *)
(* A stop is a fact on the project, from which every routing table of the  *)
(* team is worked out: its number, the deploy that is to start the app,    *)
(* and the servers that have not said yet that nothing of it runs. Each    *)
(* server reads its table, ends what no table routes, and says so with the *)
(* number its table gave. Meanwhile people stop, start and deploy, builds  *)
(* end late, the app moves, and a server may be out of reach.              *)
(*                                                                         *)
(* On a server three things start a process: a build, before any table     *)
(* names it (bins/agent/src/building.rs); the loop that keeps house, by    *)
(* the table on its disk; and the crons, by a table they read themselves   *)
(* (bins/agent/src/crons.rs). A build and a cron read first, and start a   *)
(* step later.                                                             *)
(*                                                                         *)
(* Mode "correct" is the design. Each other one gets one rule wrong:       *)
(*   "old-table"  a server answers by a table that names no stop           *)
(*   "building"   it answers while it is about to start a build            *)
(*   "cron"       it answers while a cron is about to start                *)
(*   "placed"     only the server the app is placed on is asked            *)
(*   "named"      only those it is placed on, moves from or to, and those  *)
(*                whose last word names it: not one it has left            *)
(*   "unnumbered" a word names no stop, so that of an earlier one counts   *)
(*   "any"        any deploy that goes live starts the app                 *)
(*   "unlooked"   nobody looks whether a deploy was live as it was noted   *)
(*   "late-note"  a deploy is noted for whatever stop there is by then     *)
(*   "older-note" a deploy is noted in place of a newer one                *)
(*   "same-stop"  a stop of an app that is stopped keeps the number        *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Servers,    \* the team's servers, "a" among them
    Deploys,    \* the deploys asked for: "d1", and "d2" after it
    Stops,      \* how many stops are looked at
    Crons,      \* whether the app has a command cron
    Mode

VARIABLES
    \* The project, as the control plane keeps it.
    stop,       \* [on, number, starts, waits]: whether it is stopped, and the stop
    placed,     \* the server production is placed on
    other,      \* the one it moves to, or "none". Both run it meanwhile
    moved,      \* what may happen once has: a move, or a server out of reach
    live,       \* the deploy production points at
    \* The deploys.
    job,        \* job[d]: "none", "queued", "about" (built, about to start), "started", "held" (built, not started),
                \* "live" (its end is not told yet), "over"
    on,         \* on[d]: the server that built and starts it, until it is reported
    asked,      \* asked[d]: until it is noted, the number of the stop its request read, 0 where the app ran
    note,       \* note[d]: "none", "owed" (not noted yet), "look" (noted; whether it is live is not looked at yet)
    \* The servers.
    table,      \* table[s]: the last one it read, [stop, starts, runs]
    procs,      \* procs[s]: the deploys whose processes run there
    cron,       \* cron[s]: its command cron: "none", "about" (a table is read), "runs"
    word,       \* word[s]: the stop its word under way says nothing runs for, 0 while none is
    away,       \* the server that is out of reach, or "none"
    named,      \* named[s]: its last word names the app (kept in mode "named" alone)
    \* What the claims read, and no rule does:
    since       \* while the app is stopped, the deploys a person asked for since anybody last said stop

project == <<stop, placed, other, moved, live>>
deploys == <<job, on, asked, note>>
server == <<table, procs, cron, word, away, named>>
vars == <<project, deploys, server, since>>

First == "d0"       \* what production points at to begin with
All == Deploys \cup {First}

TypeOK ==
    /\ stop \in [on: BOOLEAN, number: 0..Stops, starts: Deploys \cup {"none"}, waits: SUBSET Servers]
    /\ placed \in Servers /\ other \in Servers \cup {"none"} /\ moved \in BOOLEAN /\ live \in All
    /\ job \in [Deploys -> {"none", "queued", "about", "started", "held", "live", "over"}]
    /\ on \in [Deploys -> Servers \cup {"none"}]
    /\ asked \in [Deploys -> 0..Stops] /\ note \in [Deploys -> {"none", "owed", "look"}]
    /\ table \in [Servers -> [stop: 0..Stops, starts: Deploys \cup {"none"}, runs: All \cup {"none"}]]
    /\ procs \in [Servers -> SUBSET All]
    /\ cron \in [Servers -> {"none", "about", "runs"}]
    /\ word \in [Servers -> 0..Stops] /\ away \in Servers \cup {"none"}
    /\ named \in [Servers -> BOOLEAN]
    /\ since \subseteq Deploys

\* The routing table of a server, worked out now: a stopped app has no route, and every server is told of the stop.
TableOf(s) ==
    [stop |-> IF stop.on THEN stop.number ELSE 0,
     starts |-> IF stop.on THEN stop.starts ELSE "none",
     runs |-> IF ~stop.on /\ s \in {placed, other} THEN live ELSE "none"]

Init ==
    /\ stop = [on |-> FALSE, number |-> 0, starts |-> "none", waits |-> {}]
    /\ placed = "a" /\ other = "none" /\ moved = FALSE /\ live = First
    /\ job = [d \in Deploys |-> "none"] /\ on = [d \in Deploys |-> "none"]
    /\ asked = [d \in Deploys |-> 0] /\ note = [d \in Deploys |-> "none"]
    /\ table = [s \in Servers |-> TableOf(s)]
    /\ procs = [s \in Servers |-> IF s = "a" THEN {First} ELSE {}]
    /\ cron = [s \in Servers |-> "none"]
    /\ word = [s \in Servers |-> 0] /\ away = "none" /\ named = [s \in Servers |-> Mode = "named" /\ s = "a"]
    /\ since = {}

-----------------------------------------------------------------------------
\* People.

Asks ==
    CASE Mode = "placed" -> {placed}
      [] Mode = "named" -> {s \in Servers : s \in {placed, other} \/ named[s]}
      [] OTHER -> Servers

\* One write. An app that is stopped, with no deploy to start it, runs nowhere it did not run before: asked again, only
\* the number moves, so that no deploy asked for before this starts it.
Stop ==
    /\ stop.number < Stops
    /\ IF stop.on /\ stop.starts = "none"
       THEN stop' = [stop EXCEPT !.number = IF Mode = "same-stop" THEN @ ELSE @ + 1]
       ELSE stop' = [on |-> TRUE, number |-> stop.number + 1, starts |-> "none", waits |-> Asks]
    /\ since' = {}
    /\ UNCHANGED <<placed, other, moved, live, deploys, server>>

Runs == [stop EXCEPT !.on = FALSE, !.starts = "none", !.waits = {}]

Start ==
    /\ stop.on
    /\ stop' = Runs /\ since' = {}
    /\ UNCHANGED <<placed, other, moved, live, deploys, server>>

\* A push, or a person's deploy. A push builds nothing while the app is stopped, so one that is asked for then is a
\* person's, and is noted in a later step.
Ask(d) ==
    /\ job[d] = "none" /\ (d = "d2" => job["d1"] # "none")
    /\ job' = [job EXCEPT ![d] = "queued"]
    /\ asked' = [asked EXCEPT ![d] = IF stop.on THEN stop.number ELSE 0]
    /\ note' = [note EXCEPT ![d] = IF stop.on \/ Mode = "late-note" THEN "owed" ELSE "none"]
    /\ since' = IF stop.on THEN since \cup {d} ELSE since
    /\ UNCHANGED <<project, on, server>>

Newer(d, e) == d = "d2" /\ e = "d1"

\* Noted as the one that starts the app, for the stop its request read and no other, in place of an older one alone ...
Note(d) ==
    /\ note[d] = "owed"
    /\ note' = [note EXCEPT ![d] = "look"] /\ asked' = [asked EXCEPT ![d] = 0]
    /\ stop' = IF /\ stop.on
                  /\ stop.number = asked[d] \/ Mode = "late-note"
                  /\ ~Newer(stop.starts, d) \/ Mode = "older-note"
               THEN [stop EXCEPT !.starts = d] ELSE stop
    /\ UNCHANGED <<placed, other, moved, live, job, on, server, since>>

StartedBy(d) ==
    IF stop.on /\ (stop.starts = d \/ Mode = "any")
    THEN stop' = Runs /\ since' = {}
    ELSE UNCHANGED <<stop, since>>

\* ... and only then is it looked at: one that went live before it was noted starts the app here.
Look(d) ==
    /\ note[d] = "look"
    /\ note' = [note EXCEPT ![d] = "none"]
    /\ IF live = d /\ Mode # "unlooked" THEN StartedBy(d) ELSE UNCHANGED <<stop, since>>
    /\ UNCHANGED <<placed, other, moved, live, job, on, asked, server>>

-----------------------------------------------------------------------------
\* The app's place.

Move(s) ==
    /\ ~moved /\ s # placed
    /\ other' = s /\ moved' = TRUE
    /\ UNCHANGED <<stop, placed, live, deploys, server, since>>

\* Done, given up, or ended by a failure: it is placed on one of the two from here on. The other is asked nothing, and
\* what it ran of the app may run on.
MoveOver(s) ==
    /\ other # "none" /\ s \in {placed, other}
    /\ placed' = s /\ other' = "none"
    /\ UNCHANGED <<stop, moved, live, deploys, server, since>>

\* Its server cannot be reached, so its apps are started elsewhere (decision 0177). It may still run them.
Failover(s) ==
    /\ away = placed /\ s # placed
    /\ placed' = s
    /\ UNCHANGED <<stop, other, moved, live, deploys, server, since>>

-----------------------------------------------------------------------------
\* A build.

At(s) == away # s

\* Built, however long that took. Its server claimed it while the app was placed there, which it may not be any more, and
\* asks the last table it read whether it is started ...
Built(d, s) ==
    /\ job[d] = "queued" /\ (s = placed \/ moved)
    /\ \A e \in Deploys : on[e] # s
    /\ IF table[s].stop = 0 \/ table[s].starts = d
       THEN job' = [job EXCEPT ![d] = "about"] /\ on' = [on EXCEPT ![d] = s]
       ELSE job' = [job EXCEPT ![d] = "held"] /\ UNCHANGED on
    /\ UNCHANGED <<project, asked, note, server, since>>

\* ... and it is started a step later, whatever table was read meanwhile.
Launch(d) ==
    /\ job[d] = "about"
    /\ job' = [job EXCEPT ![d] = "started"]
    /\ procs' = [procs EXCEPT ![on[d]] = @ \cup {d}]
    /\ UNCHANGED <<project, on, asked, note, table, cron, word, away, named, since>>

Fail(d) ==
    /\ job[d] = "started"
    /\ job' = [job EXCEPT ![d] = "over"] /\ on' = [on EXCEPT ![d] = "none"]
    /\ UNCHANGED <<project, asked, note, server, since>>

\* It goes live, unless a newer one has (decision 0040) ...
Report(d) ==
    /\ job[d] \in {"started", "held"} /\ (away = "none" \/ away # on[d])
    /\ IF Newer(live, d)
       THEN job' = [job EXCEPT ![d] = "over"] /\ UNCHANGED live
       ELSE job' = [job EXCEPT ![d] = "live"] /\ live' = d
    /\ on' = [on EXCEPT ![d] = "none"]
    /\ UNCHANGED <<stop, placed, other, moved, asked, note, server, since>>

\* ... and starts the app in a later step, if it is the one that is to.
Tell(d) ==
    /\ job[d] = "live"
    /\ job' = [job EXCEPT ![d] = "over"]
    /\ StartedBy(d)
    /\ UNCHANGED <<placed, other, moved, live, on, asked, note, server>>

-----------------------------------------------------------------------------
\* A server.

\* The app's server is out of reach for a while. Its processes, its crons and what it is about to start go on.
Goes ==
    /\ ~moved
    /\ away' = placed /\ moved' = TRUE
    /\ UNCHANGED <<stop, placed, other, live, deploys, table, procs, cron, word, named, since>>

Returns ==
    /\ away \in Servers
    /\ away' = "none"
    /\ UNCHANGED <<project, deploys, table, procs, cron, word, named, since>>

Read(s) ==
    /\ At(s) /\ table[s] # TableOf(s)
    /\ table' = [table EXCEPT ![s] = TableOf(s)]
    /\ UNCHANGED <<project, deploys, procs, cron, word, away, named, since>>

\* Keeping house: what its table routes and does not run, crashed or never started, is started. One step: it and the
\* answer below take turns, as whatever keeps house does today (`keeping`, bins/agent/src/building.rs).
Keep(s) ==
    /\ table[s].runs \notin procs[s] \cup {"none"}
    /\ procs' = [procs EXCEPT ![s] = @ \cup {table[s].runs}]
    /\ UNCHANGED <<project, deploys, table, cron, word, away, named, since>>

\* What no table routes ends, some time after the table was read. What is being built is left alone.
End(s, d) ==
    /\ d \in procs[s] /\ table[s].runs # d
    /\ d \in Deploys => on[d] # s
    /\ procs' = [procs EXCEPT ![s] = @ \ {d}]
    /\ UNCHANGED <<project, deploys, table, cron, word, away, named, since>>

\* The crons read a table of their own, never by one kept while the server is out of reach.
CronDue(s) ==
    /\ Crons /\ cron[s] = "none" /\ At(s) /\ s = placed /\ ~stop.on
    /\ cron' = [cron EXCEPT ![s] = "about"]
    /\ UNCHANGED <<project, deploys, table, procs, word, away, named, since>>

CronRuns(s) ==
    /\ cron[s] = "about"
    /\ cron' = [cron EXCEPT ![s] = "runs"]
    /\ UNCHANGED <<project, deploys, table, procs, word, away, named, since>>

\* It ends by itself, whatever the table says by then.
CronEnds(s) ==
    /\ cron[s] = "runs"
    /\ cron' = [cron EXCEPT ![s] = "none"]
    /\ UNCHANGED <<project, deploys, table, procs, word, away, named, since>>

\* Nothing of the app runs here, nor is about to, but for the deploy that is to start it.
Quiet(s) ==
    /\ procs[s] \subseteq {table[s].starts}
    /\ cron[s] = "none" \/ (Mode = "cron" /\ cron[s] = "about")
    /\ \A d \in Deploys : on[d] = s => d = table[s].starts \/ Mode = "building"

\* Said again with every word, for as long as its table names the stop.
Answer(s) ==
    /\ At(s) /\ Quiet(s) /\ word[s] = 0
    /\ word' = [word EXCEPT ![s] = IF Mode = "old-table" THEN stop.number ELSE table[s].stop]
    /\ word'[s] # 0
    /\ UNCHANGED <<project, deploys, table, procs, cron, away, named, since>>

\* A word is taken however late it comes. It counts only for the stop it names.
Hear(s) ==
    /\ word[s] # 0
    /\ word' = [word EXCEPT ![s] = 0]
    /\ stop' = IF stop.on /\ (word[s] = stop.number \/ Mode = "unnumbered")
               THEN [stop EXCEPT !.waits = @ \ {s}] ELSE stop
    /\ UNCHANGED <<placed, other, moved, live, deploys, table, procs, cron, away, named, since>>

\* The word it sends of the apps it serves today, which lists what its table routes.
Lists(s) ==
    /\ Mode = "named" /\ At(s) /\ named[s] # (table[s].runs # "none")
    /\ named' = [named EXCEPT ![s] = ~@]
    /\ UNCHANGED <<project, deploys, table, procs, cron, word, away, since>>

-----------------------------------------------------------------------------
\* The app runs, and nobody has anything more to ask: a place to rest.
Rest == ~stop.on /\ live \in procs[placed] /\ UNCHANGED vars

Next ==
    \/ Rest \/ Stop \/ Start \/ Goes \/ Returns
    \/ \E d \in Deploys :
        \/ Ask(d) \/ Note(d) \/ Look(d) \/ Launch(d) \/ Fail(d) \/ Report(d) \/ Tell(d)
        \/ \E s \in Servers : Built(d, s)
    \/ \E s \in Servers :
        \/ Move(s) \/ MoveOver(s) \/ Failover(s) \/ Read(s) \/ Keep(s)
        \/ CronDue(s) \/ CronRuns(s) \/ CronEnds(s) \/ Answer(s) \/ Hear(s) \/ Lists(s)
        \/ \E d \in All : End(s, d)

\* A server comes back, a build and a cron end within their time limits, and what a program owes it does. Nobody has to
\* stop, start or deploy, and a move may stay under way for ever.
Fairness ==
    /\ WF_vars(Returns)
    /\ \A d \in Deploys :
        /\ WF_vars(Note(d)) /\ WF_vars(Look(d)) /\ WF_vars(Launch(d)) /\ WF_vars(Report(d))
        /\ WF_vars(Tell(d))
    /\ \A s \in Servers :
        /\ WF_vars(Read(s)) /\ WF_vars(Keep(s)) /\ WF_vars(CronRuns(s)) /\ WF_vars(CronEnds(s))
        /\ WF_vars(Answer(s)) /\ WF_vars(Hear(s)) /\ \A d \in All : WF_vars(End(s, d))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
\* What a server runs of the app, beside the build of a deploy asked for since the stop.
RunsOn(s) == procs[s] \ since # {} \/ cron[s] = "runs"

\* "Stopped" is said only once it is so.
StoppedIsTrue == stop.on /\ stop.waits = {} => \A s \in Servers : ~RunsOn(s)

\* Whoever says stop, the app is stopped, and no deploy asked for before it is to start it.
StopStops == [][stop'.number # stop.number => stop'.on /\ stop'.starts = "none"]_vars

\* Only a person starts the app, whose step is of no deploy, or a deploy a person asked for since anybody last said stop,
\* and then what production points at is one of those: the version that was stopped does not come back first.
StartedOnPurpose ==
    [][stop.on /\ ~stop'.on =>
        \/ deploys' = deploys
        \/ live \in since /\ \E d \in since : job'[d] # job[d] \/ note'[d] # note[d]]_vars

\* A server is waited for until its word about this very stop is there.
OwnWord ==
    [][\A s \in stop.waits : stop'.on /\ stop'.number = stop.number /\ s \notin stop'.waits
                                => word[s] = stop.number]_vars

\* A stopped app ends everywhere, and then that is said.
EndsEverywhere == stop.on ~> (~stop.on \/ \A s \in Servers : ~RunsOn(s))
SaysSo == stop.on ~> (~stop.on \/ stop.waits = {})

\* Started, it runs again where it is placed.
RunsAgain == ~stop.on ~> (stop.on \/ live \in procs[placed])

\* The newest deploy asked for while the app is stopped starts it once it is live, unless somebody says stop again.
Newest(d) == d \in since /\ \A e \in since : ~Newer(e, d)
DeployStarts == \A d \in Deploys : (stop.on /\ live = d /\ Newest(d)) ~> (~stop.on \/ ~Newest(d))
=============================================================================
