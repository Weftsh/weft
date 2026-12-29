----------------------------- MODULE ProjectStop -----------------------------
(***************************************************************************)
(* A team stops an app and starts it again (decision 1829, epic #1828).    *)
(*                                                                         *)
(* A stop is a fact on the project, from which every routing table of the  *)
(* team is worked out: its number, the deploy that is to start the app,    *)
(* and the servers that have not said yet that nothing of it runs. Each    *)
(* server reads its table, ends what no table routes, and says so with the *)
(* number its table gave. Meanwhile people stop, start and deploy, builds  *)
(* take long, the app moves, and a server may be out of reach.             *)
(*                                                                         *)
(* On a server three things run something of the app: a build, which       *)
(* compiles and then starts it before any table names it                   *)
(* (bins/agent/src/building.rs); the loop that keeps house, by the table   *)
(* on its disk, and a visitor's wake beside it; and the crons, by a table  *)
(* they read themselves (bins/agent/src/crons.rs). What takes time has a   *)
(* start and an end here, so that anything may happen in between.          *)
(*                                                                         *)
(* Mode "correct" is the design. Each other one gets one rule wrong:       *)
(*   "old-table"  a server answers by a table that names no stop           *)
(*   "queued"     a server builds what it was handed, whatever its table   *)
(*                says by then                                             *)
(*   "once"       it looks as it is handed the build, not as it begins     *)
(*   "unasked"    it asks for no table then, and goes by the one it has    *)
(*   "compiling"  it answers while it compiles                             *)
(*   "building"   it answers while it is about to start a build            *)
(*   "handed"     the control plane hands out a build from before a stop   *)
(*   "unchecked"  it takes the report of one, whatever was stopped since   *)
(*   "cron"       it answers while a cron is about to start                *)
(*   "house"      it answers while what its table routed, a crashed worker *)
(*                say, is about to be started again                        *)
(*   "placed"     only the server the app is placed on is asked            *)
(*   "named"      only those it is placed on, moves from or to, and those  *)
(*                whose last word names it: not one it has left            *)
(*   "unnumbered" a word names no stop, so that of an earlier one counts   *)
(*   "any"        any deploy that goes live starts the app                 *)
(*   "queued-first" a deploy's build is queued before the deploy is noted  *)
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
    job,        \* job[d]: "none", "asked", "queued", "leased", "live" (its end is not told yet), "over", "failed", or
                \* "refused": it was not built, or does not go live, because the app was stopped
    on,         \* on[d]: the server that holds its lease
    asked,      \* asked[d]: the number of the last stop as its request read it, which the deploy keeps
    owed,       \* the deploys that are asked for and not noted yet
    \* The servers.
    table,      \* table[s]: the last one it read, [stop, starts, runs]
    build,      \* build[s]: [of, at], the deploy it has in hand, and how far that is: "taken", "builds" (it compiles),
                \* "about" (to be started), "started"; "sure" in the mode "once"
    procs,      \* procs[s]: the deploys whose processes run there
    cron,       \* cron[s]: its command cron: "none", "about" (a table is read), "runs"
    house,      \* house[s]: the deploy that is about to be started because a table read by then routes it, or "none"
    word,       \* word[s]: the stop its word under way says nothing runs for, 0 while none is
    away,       \* the server that is out of reach, or "none"
    named,      \* named[s]: its last word names the app (kept in mode "named" alone)
    \* What the claims read, and no rule does:
    old         \* the deploys that were asked for before anybody last said stop

project == <<stop, placed, other, moved, live>>
deploys == <<job, on, asked, owed>>
server == <<table, build, procs, cron, house, word, away, named>>
vars == <<project, deploys, server, old>>

First == "d0"       \* what production points at to begin with
All == Deploys \cup {First}
Idle == [of |-> "none", at |-> "none"]

TypeOK ==
    /\ stop \in [on: BOOLEAN, number: 0..Stops, starts: Deploys \cup {"none"}, waits: SUBSET Servers]
    /\ placed \in Servers /\ other \in Servers \cup {"none"} /\ moved \in BOOLEAN /\ live \in All
    /\ job \in [Deploys -> {"none", "asked", "queued", "leased", "live", "over", "failed", "refused"}]
    /\ on \in [Deploys -> Servers \cup {"none"}]
    /\ asked \in [Deploys -> 0..Stops] /\ owed \subseteq Deploys
    /\ build \in [Servers -> [of: Deploys \cup {"none"},
                             at: {"none", "taken", "sure", "builds", "about", "started"}]]
    /\ table \in [Servers -> [stop: 0..Stops, starts: Deploys \cup {"none"}, runs: All \cup {"none"}]]
    /\ procs \in [Servers -> SUBSET All]
    /\ cron \in [Servers -> {"none", "about", "runs"}] /\ house \in [Servers -> All \cup {"none"}]
    /\ word \in [Servers -> 0..Stops] /\ away \in Servers \cup {"none"}
    /\ named \in [Servers -> BOOLEAN]
    /\ old \subseteq Deploys

\* The routing table of a server, worked out now: a stopped app has no route, and every server is told of the stop.
TableOf(s) ==
    [stop |-> IF stop.on THEN stop.number ELSE 0,
     starts |-> IF stop.on THEN stop.starts ELSE "none",
     runs |-> IF ~stop.on /\ s \in {placed, other} THEN live ELSE "none"]

Init ==
    /\ stop = [on |-> FALSE, number |-> 0, starts |-> "none", waits |-> {}]
    /\ placed = "a" /\ other = "none" /\ moved = FALSE /\ live = First
    /\ job = [d \in Deploys |-> "none"] /\ on = [d \in Deploys |-> "none"]
    /\ asked = [d \in Deploys |-> 0] /\ owed = {}
    /\ table = [s \in Servers |-> TableOf(s)]
    /\ build = [s \in Servers |-> Idle]
    /\ procs = [s \in Servers |-> IF s = "a" THEN {First} ELSE {}]
    /\ cron = [s \in Servers |-> "none"] /\ house = [s \in Servers |-> "none"]
    /\ word = [s \in Servers |-> 0] /\ away = "none" /\ named = [s \in Servers |-> Mode = "named" /\ s = "a"]
    /\ old = {}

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
    /\ old' = {d \in Deploys : job[d] # "none"}
    /\ UNCHANGED <<placed, other, moved, live, deploys, server>>

Runs == [stop EXCEPT !.on = FALSE, !.starts = "none", !.waits = {}]

Start ==
    /\ stop.on
    /\ stop' = Runs
    /\ UNCHANGED <<placed, other, moved, live, deploys, server, old>>

\* A push, or a deploy somebody asks for: the request reads the project here, and goes on in a later step. A push builds
\* nothing while the app is stopped, so what is asked for then is no push.
Ask(d) ==
    /\ job[d] = "none" /\ (d = "d2" => job["d1"] # "none")
    /\ job' = [job EXCEPT ![d] = IF Mode = "queued-first" THEN "queued" ELSE "asked"]
    /\ asked' = [asked EXCEPT ![d] = stop.number]
    /\ owed' = owed \cup {d}
    /\ UNCHANGED <<project, on, server, old>>

Newer(d, e) == d = "d2" /\ e = "d1"

\* Noted as the one that starts the app, for the stop its request read and no other, in place of an older one alone. Its
\* build is queued after that, so whoever is handed it finds the note. Nothing looks at either in between: one step.
Note(d) ==
    /\ d \in owed
    /\ owed' = owed \ {d}
    /\ asked' = IF Mode = "late-note" THEN [asked EXCEPT ![d] = stop.number] ELSE asked
    /\ job' = IF job[d] = "asked" THEN [job EXCEPT ![d] = "queued"] ELSE job
    /\ stop' = IF /\ stop.on
                  /\ stop.number = asked'[d]
                  /\ ~Newer(stop.starts, d) \/ Mode = "older-note"
               THEN [stop EXCEPT !.starts = d] ELSE stop
    /\ UNCHANGED <<placed, other, moved, live, on, server, old>>

-----------------------------------------------------------------------------
\* The app's place.

Move(s) ==
    /\ ~moved /\ s # placed
    /\ other' = s /\ moved' = TRUE
    /\ UNCHANGED <<stop, placed, live, deploys, server, old>>

\* Done, given up, or ended by a failure: it is placed on one of the two from here on. The other is asked nothing, and
\* what it ran of the app may run on.
MoveOver(s) ==
    /\ other # "none" /\ s \in {placed, other}
    /\ placed' = s /\ other' = "none"
    /\ UNCHANGED <<stop, moved, live, deploys, server, old>>

\* Its server cannot be reached, so its apps are started elsewhere (decision 0177). It may still run them.
Failover(s) ==
    /\ away = placed /\ s # placed
    /\ placed' = s
    /\ UNCHANGED <<stop, other, moved, live, deploys, server, old>>

-----------------------------------------------------------------------------
\* A build.

At(s) == away # s

\* What the control plane asks as it hands a build out and as it takes its report: the app was stopped since the deploy was
\* asked for, also if it was started again after that, or it is stopped and another deploy is to start it.
Passed(d) == asked[d] # stop.number \/ (stop.on /\ stop.starts # d)

\* A table that says the app is stopped, and not that this deploy is to start it.
Bars(t, d) == t.stop # 0 /\ t.starts # d

\* How a deploy's job ends, if this server still holds it.
Ends(d, s, how) ==
    IF on[d] = s THEN job' = [job EXCEPT ![d] = how] /\ on' = [on EXCEPT ![d] = "none"] ELSE UNCHANGED <<job, on>>

\* A build that may not go live any more is handed to nobody, and its deploy ends.
TurnAway(d) ==
    /\ job[d] = "queued" /\ Passed(d) /\ Mode # "handed"
    /\ job' = [job EXCEPT ![d] = "refused"]
    /\ UNCHANGED <<project, on, asked, owed, server, old>>

\* A server is handed the build, and asks for its table after that: one step, for nobody sees a build that was handed out.
\* Any server: the app's, the one it was on as the deploy was asked for, or one that builds ahead for it (decision 0094).
Take(d, s) ==
    /\ job[d] = "queued" /\ (Passed(d) => Mode = "handed") /\ At(s) /\ build[s] = Idle
    /\ job' = [job EXCEPT ![d] = "leased"] /\ on' = [on EXCEPT ![d] = s]
    /\ table' = IF Mode = "unasked" THEN table ELSE [table EXCEPT ![s] = TableOf(s)]
    /\ build' = [build EXCEPT ![s] =
           [of |-> d, at |-> IF Mode = "once" /\ ~Bars(TableOf(s), d) THEN "sure" ELSE "taken"]]
    /\ UNCHANGED <<project, asked, owed, procs, cron, house, word, away, named, old>>

\* It begins to compile, or refuses, by the last table it has as it begins ...
Begin(s) ==
    /\ build[s].at \in {"taken", "sure"}
    /\ LET d == build[s].of IN
       IF Bars(table[s], d) /\ build[s].at = "taken" /\ Mode # "queued"
       THEN build' = [build EXCEPT ![s] = Idle] /\ Ends(d, s, "refused")
       ELSE build' = [build EXCEPT ![s].at = "builds"] /\ UNCHANGED <<job, on>>
    /\ UNCHANGED <<project, asked, owed, table, procs, cron, house, word, away, named, old>>

\* ... and, however much later it has compiled, looks again before it starts it ...
Built(s) ==
    /\ build[s].at = "builds"
    /\ LET d == build[s].of IN
       IF Bars(table[s], d)
       THEN build' = [build EXCEPT ![s] = Idle] /\ Ends(d, s, "refused")
       ELSE build' = [build EXCEPT ![s].at = "about"] /\ UNCHANGED <<job, on>>
    /\ UNCHANGED <<project, asked, owed, table, procs, cron, house, word, away, named, old>>

\* ... which it does a step later, whatever table was read meanwhile.
Launch(s) ==
    /\ build[s].at = "about"
    /\ build' = [build EXCEPT ![s].at = "started"]
    /\ procs' = [procs EXCEPT ![s] = @ \cup {build[s].of}]
    /\ UNCHANGED <<project, deploys, table, cron, house, word, away, named, old>>

\* It does not compile, or does not stand its check.
Fail(s) ==
    /\ build[s].at \in {"builds", "started"}
    /\ build' = [build EXCEPT ![s] = Idle] /\ Ends(build[s].of, s, "failed")
    /\ UNCHANGED <<project, asked, owed, table, procs, cron, house, word, away, named, old>>

\* Checked, it goes live, unless a newer one has (decision 0040) or the app was stopped since it was asked for. Whatever the
\* server knew as it looked, this is asked in the write that moves production. Refused, what runs of it ends as no table
\* routes it ...
Report(s) ==
    /\ build[s].at = "started" /\ At(s) /\ on[build[s].of] = s
    /\ LET d == build[s].of IN
       /\ LET how == CASE Passed(d) /\ Mode # "unchecked" -> "refused"
                       [] Newer(live, d) -> "over"
                       [] OTHER -> "live"
          IN job' = [job EXCEPT ![d] = how] /\ live' = IF how = "live" THEN d ELSE live
       /\ on' = [on EXCEPT ![d] = "none"]
    /\ build' = [build EXCEPT ![s] = Idle]
    /\ UNCHANGED <<stop, placed, other, moved, asked, owed, table, procs, cron, house, word, away, named, old>>

\* ... and starts the app in a later step, if it is the one that is to.
Tell(d) ==
    /\ job[d] = "live"
    /\ job' = [job EXCEPT ![d] = "over"]
    /\ IF stop.on /\ (stop.starts = d \/ Mode = "any")
       THEN stop' = Runs
       ELSE UNCHANGED stop
    /\ UNCHANGED <<placed, other, moved, live, on, asked, owed, server, old>>

\* The lease of a server out of reach runs out, and the build is queued again. That server goes on with it ...
Lapse(d) ==
    /\ job[d] = "leased" /\ away = on[d]
    /\ job' = [job EXCEPT ![d] = "queued"] /\ on' = [on EXCEPT ![d] = "none"]
    /\ UNCHANGED <<project, asked, owed, server, old>>

\* ... until it hears that it is not its own any more.
Drop(s) ==
    /\ build[s] # Idle /\ At(s) /\ on[build[s].of] # s
    /\ build' = [build EXCEPT ![s] = Idle]
    /\ UNCHANGED <<project, deploys, table, procs, cron, house, word, away, named, old>>

-----------------------------------------------------------------------------
\* A server.

\* The app's server is out of reach for a while. Its processes, its crons and what it is about to start go on.
Goes ==
    /\ ~moved
    /\ away' = placed /\ moved' = TRUE
    /\ UNCHANGED <<stop, placed, other, live, deploys, table, build, procs, cron, house, word, named, old>>

Returns ==
    /\ away \in Servers
    /\ away' = "none"
    /\ UNCHANGED <<project, deploys, table, build, procs, cron, house, word, named, old>>

Read(s) ==
    /\ At(s) /\ table[s] # TableOf(s)
    /\ table' = [table EXCEPT ![s] = TableOf(s)]
    /\ UNCHANGED <<project, deploys, build, procs, cron, house, word, away, named, old>>

\* Keeping house: what its table routes and does not run, crashed or never started, or frozen until a visitor comes ...
Looks(s) ==
    /\ house[s] = "none" /\ table[s].runs \notin procs[s] \cup {"none"}
    /\ house' = [house EXCEPT ![s] = table[s].runs]
    /\ UNCHANGED <<project, deploys, table, build, procs, cron, word, away, named, old>>

\* ... is started a step later, whatever table was read meanwhile.
Keep(s) ==
    /\ house[s] # "none"
    /\ procs' = [procs EXCEPT ![s] = @ \cup {house[s]}]
    /\ house' = [house EXCEPT ![s] = "none"]
    /\ UNCHANGED <<project, deploys, table, build, cron, word, away, named, old>>

\* What no table routes ends, some time after the table was read. What is being built is left alone.
End(s, d) ==
    /\ d \in procs[s] /\ table[s].runs # d
    /\ build[s].of # d
    /\ procs' = [procs EXCEPT ![s] = @ \ {d}]
    /\ UNCHANGED <<project, deploys, table, build, cron, house, word, away, named, old>>

\* The crons read a table of their own, never by one kept while the server is out of reach.
CronDue(s) ==
    /\ Crons /\ cron[s] = "none" /\ At(s) /\ s = placed /\ ~stop.on
    /\ cron' = [cron EXCEPT ![s] = "about"]
    /\ UNCHANGED <<project, deploys, table, build, procs, house, word, away, named, old>>

CronRuns(s) ==
    /\ cron[s] = "about"
    /\ cron' = [cron EXCEPT ![s] = "runs"]
    /\ UNCHANGED <<project, deploys, table, build, procs, house, word, away, named, old>>

\* It ends by itself, whatever the table says by then.
CronEnds(s) ==
    /\ cron[s] = "runs"
    /\ cron' = [cron EXCEPT ![s] = "none"]
    /\ UNCHANGED <<project, deploys, table, build, procs, house, word, away, named, old>>

\* Nothing of the app runs here or is built, nor is about to be started, but for the deploy that is to start it. A build
\* that it was handed and has not begun does not count: it will look at this table, or a newer one, as it begins.
Quiet(s) ==
    /\ procs[s] \subseteq {table[s].starts}
    /\ cron[s] = "none" \/ (Mode = "cron" /\ cron[s] = "about")
    /\ house[s] = "none" \/ Mode = "house"
    /\ \/ build[s].at \in {"none", "taken", "sure"} \/ build[s].of = table[s].starts
       \/ Mode = "compiling" /\ build[s].at = "builds"
       \/ Mode = "building" /\ build[s].at = "about"

\* Said again with every word, for as long as its table names the stop.
Answer(s) ==
    /\ At(s) /\ Quiet(s) /\ word[s] = 0
    /\ word' = [word EXCEPT ![s] = IF Mode = "old-table" THEN stop.number ELSE table[s].stop]
    /\ word'[s] # 0
    /\ UNCHANGED <<project, deploys, table, build, procs, cron, house, away, named, old>>

\* A word is taken however late it comes. It counts only for the stop it names.
Hear(s) ==
    /\ word[s] # 0
    /\ word' = [word EXCEPT ![s] = 0]
    /\ stop' = IF stop.on /\ (word[s] = stop.number \/ Mode = "unnumbered")
               THEN [stop EXCEPT !.waits = @ \ {s}] ELSE stop
    /\ UNCHANGED <<placed, other, moved, live, deploys, table, build, procs, cron, house, away, named, old>>

\* The word it sends of the apps it serves today, which lists what its table routes.
Lists(s) ==
    /\ Mode = "named" /\ At(s) /\ named[s] # (table[s].runs # "none")
    /\ named' = [named EXCEPT ![s] = ~@]
    /\ UNCHANGED <<project, deploys, table, build, procs, cron, house, word, away, old>>

-----------------------------------------------------------------------------
\* The app runs, and nobody has anything more to ask: a place to rest.
Rest == ~stop.on /\ live \in procs[placed] /\ UNCHANGED vars

Next ==
    \/ Rest \/ Stop \/ Start \/ Goes \/ Returns
    \/ \E d \in Deploys :
        \/ Ask(d) \/ Note(d) \/ Tell(d) \/ Lapse(d) \/ TurnAway(d) \/ \E s \in Servers : Take(d, s)
    \/ \E s \in Servers :
        \/ Move(s) \/ MoveOver(s) \/ Failover(s) \/ Read(s) \/ Looks(s) \/ Keep(s)
        \/ Begin(s) \/ Built(s) \/ Launch(s) \/ Fail(s) \/ Report(s) \/ Drop(s)
        \/ CronDue(s) \/ CronRuns(s) \/ CronEnds(s) \/ Answer(s) \/ Hear(s) \/ Lists(s)
        \/ \E d \in All : End(s, d)

\* A server comes back, a build and a cron end within their time limits, and what a program owes it does. Nobody has to
\* stop, start or deploy, and a move may stay under way for ever.
Fairness ==
    /\ WF_vars(Returns)
    /\ \A d \in Deploys :
        /\ WF_vars(Note(d)) /\ WF_vars(Tell(d)) /\ WF_vars(TurnAway(d)) /\ WF_vars(\E s \in Servers : Take(d, s))
    /\ \A s \in Servers :
        /\ WF_vars(Read(s)) /\ WF_vars(Looks(s)) /\ WF_vars(Keep(s)) /\ WF_vars(CronRuns(s)) /\ WF_vars(CronEnds(s))
        /\ WF_vars(Begin(s)) /\ WF_vars(Built(s)) /\ WF_vars(Launch(s)) /\ WF_vars(Report(s)) /\ WF_vars(Drop(s))
        /\ WF_vars(Answer(s)) /\ WF_vars(Hear(s)) /\ \A d \in All : WF_vars(End(s, d))

Spec == Init /\ [][Next]_vars /\ Fairness
=============================================================================
