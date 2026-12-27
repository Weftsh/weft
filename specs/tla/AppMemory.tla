------------------------------ MODULE AppMemory ------------------------------
(***************************************************************************)
(* How much memory an app has set aside on its server, and how that figure *)
(* changes while the app is deployed or moved (decision 0257;              *)
(* crates/application/src/{builds,builds_end,moving}.rs, the pool's lock   *)
(* in crates/adapters/postgres/src/pool.rs, bins/agent/src/limits.rs).     *)
(*                                                                         *)
(* A person says what the project wants, at any time. A deploy is handed   *)
(* to the app's server with that figure: more is set aside in the step     *)
(* that finds the room, less only once it is live. With no room there, the *)
(* app moves to a server that has it, the figure booked on that one, and   *)
(* the deploy is handed out after the switch. Such a move may be cancelled *)
(* (the target cannot stage the build, or is lost), and that server is not *)
(* booked again until a newer deploy is made. A build's lease may lapse,   *)
(* and the deploy is handed out again, after a newer one too. Another app  *)
(* comes, takes more and goes, at any time.                                *)
(*                                                                         *)
(* The app may leave its server for another cause, at any time: a drain    *)
(* moves it, and a deploy handed out meanwhile goes on with the figure the *)
(* app has; or the server fails, and the app starts on another. There it   *)
(* has the figure it had, or the default, more or less than that (choices  *)
(* 7 and 9). The default then stays until the next deploy is handed out    *)
(* (Lands).                                                                *)
(*                                                                         *)
(* A deploy that ends ready goes live, unless a newer one is, and its      *)
(* figure is set aside in a later step (Settle), for the control plane may *)
(* stop between the two: by the server's report, repeated or late, or by   *)
(* the next look at the apps, which is owed. Only the deploy that has the  *)
(* say does that, `by`: the newest one handed out. While a move holds room *)
(* it waits. A move for memory leaves the say where it is, and the booked  *)
(* figure is from then on that deploy's too, so its report gives no room   *)
(* back (Lands).                                                           *)
(*                                                                         *)
(* An agent hears what to hold the live version to (Told), raises its      *)
(* process at once, and lowers it only while it uses less. The process a   *)
(* deploy starts has that deploy's figure from the start. A person may     *)
(* roll back, once: the version before may still run, with any figure it   *)
(* had, and production keeps what is set aside.                            *)
(*                                                                         *)
(* Mode is "careful", or a naive version the checks must catch:            *)
(*   unlocked     looks for room, and sets it aside in a later step        *)
(*   lower-first  sets less aside as the deploy is handed out              *)
(*   late         any deploy's report sets the figure, not only `by`'s     *)
(*   booked       changes the figure while a drain's move holds the old    *)
(*                one on the target                                        *)
(*   squeeze      lowers a running process below what it uses              *)
(*   again        books a move where one was cancelled for this deploy     *)
(*   handed       hands the waiting deploy to the server the app is        *)
(*                leaving for want of room                                 *)
(*   raised       tells the agent what is set aside, also while that is    *)
(*                still more than the live deploy was given                *)
(*   once         sets the live deploy's figure aside as it goes live or   *)
(*                never, though a move held room just then                 *)
(*   returned     leaves the figure of the deploy with the say as it was   *)
(*                when a move for memory switches, so its next report gives *)
(*                back the room the app moved for                          *)
(*   restored     sets the live deploy's figure aside again after the app  *)
(*                got another server with the default                       *)
(*   ignored      hands a deploy out with the figure the app has, not the  *)
(*                one the setting says                                     *)
(*                                                                         *)
(* Left out: more than one instance of the app on its server; a production *)
(* spread over several servers; the previews of several branches, which    *)
(* share one figure; agents from before this, which hold an app to 512 or  *)
(* 256 MB whatever a deploy asks (that an app which gets such a server has *)
(* the default there is in); and the moment in every deploy when the old   *)
(* and the new version run side by side, each held to its figure and one   *)
(* figure set aside for both. So are an app with nothing routed yet, whose *)
(* target builds the deploy before the switch (UnroutedMoves); the steps   *)
(* of a move between booked and switched (Moves); how a server is found to *)
(* have failed, and which of its apps goes where (ServerFailover); a       *)
(* promote, and what a deploy made after a rollback goes live as           *)
(* (Deploys); and the report of a build whose lease lapsed, which the      *)
(* queue refuses (JobLease).                                               *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Servers,
    Home,        \* where the app is at first
    Cap,         \* Cap[s]: the memory server s has
    MaxFigure,   \* the figures are 1..MaxFigure
    MaxDeploys,  \* deploys made, the one live at first included
    MaxLeaves,   \* times the app leaves its server for another cause than memory: a drain's move, or the server failed
    MaxLapses,   \* leases that lapse
    MaxUse,      \* the most a process uses, when it may
    Mode

Figures == 1..MaxFigure
Deploys == 1..MaxDeploys
Default == 2                    \* the 512 MB of an app that sets nothing, as this one at first
Nowhere == "nowhere"
Gone == "gone"
NoMove == [to |-> Nowhere, figure |-> 0, memory |-> FALSE, another |-> FALSE]

VARIABLES
    wanted,     \* what the project's setting says
    made,       \* the newest deploy made
    state,      \* state[d]: "none", "waits", "builds", "ready" or "failed"
    given,      \* given[d]: the figure d was last handed out with, or 0
    live,       \* the deploy that serves
    back,       \* a person rolled back: no deploy goes live by itself since
    by,         \* the deploy that has the say over the figure: the newest one handed out, whatever moves the app
    place,      \* the server the app is on
    aside,      \* what is set aside for it there
    floor,      \* what the live version may count on: what it went live with, or was given by a change of server since
    move,       \* the move that holds room: its target, the figure booked there, whether it is for memory,
                \* and whether that is another figure than the app had, which one for memory always is
    refused,    \* the servers that cancelled a move for memory since the newest deploy was made
    waited,     \* a move for memory has switched, and its deploy is still to be handed out
    leaves, lapses,
    other,      \* the other app: where it is, and what is set aside for it
    limit,      \* what the live version's process is held to
    used,       \* what it uses
    looked      \* "unlocked" alone: room was seen, and is still to be set aside

deploys == <<made, state, given, live, back>>
figure == <<by, place, aside, floor, move, refused, waited>>
process == <<limit, used>>
budgets == <<leaves, lapses>>
vars == <<wanted, deploys, figure, budgets, other, process, looked>>

TypeOK ==
    /\ wanted \in Figures
    /\ made \in Deploys
    /\ state \in [Deploys -> {"none", "waits", "builds", "ready", "failed"}]
    /\ given \in [Deploys -> 0..MaxFigure]
    /\ live \in Deploys /\ by \in Deploys
    /\ back \in BOOLEAN /\ waited \in BOOLEAN /\ looked \in BOOLEAN
    /\ place \in Servers /\ aside \in Figures /\ floor \in Figures
    /\ move \in {NoMove} \cup [to : Servers, figure : Figures, memory : BOOLEAN, another : BOOLEAN]
    /\ refused \subseteq Servers
    /\ leaves \in 0..MaxLeaves /\ lapses \in 0..MaxLapses
    /\ other \in [on : Servers \cup {Nowhere, Gone}, figure : 0..MaxFigure]
    /\ limit \in Figures /\ used \in 0..MaxUse

Init ==
    /\ wanted = Default
    /\ made = 1 /\ live = 1 /\ by = 1 /\ back = FALSE
    /\ state = [d \in Deploys |-> IF d = 1 THEN "ready" ELSE "none"]
    /\ given = [d \in Deploys |-> IF d = 1 THEN Default ELSE 0]
    /\ place = Home /\ aside = Default /\ floor = Default /\ move = NoMove /\ refused = {} /\ waited = FALSE
    /\ leaves = 0 /\ lapses = 0
    /\ other = [on |-> Nowhere, figure |-> 0]
    /\ limit = Default /\ used = 0
    /\ looked = FALSE

Moving == move # NoMove
ForMemory == Moving /\ move.memory

\* What server s has promised: set aside for the apps on it, and booked by a move onto it.
Promised(s) ==
    (IF place = s THEN aside ELSE 0) + (IF move.to = s THEN move.figure ELSE 0)
        + (IF other.on = s THEN other.figure ELSE 0)
HasRoom(s, more) == Promised(s) + more <= Cap[s]
\* Whether the app's own server has room for `f`, counting what the app has there.
Fits(f) == f <= aside \/ HasRoom(place, f - aside)

\* What the agent is told to hold the live version to: what is set aside, unless the live deploy has the say and was
\* given less.
Told == IF live = by /\ Mode # "raised" THEN given[by] ELSE aside

(* ---- a person ---- *)

Set(f) ==
    /\ f # wanted /\ wanted' = f
    /\ UNCHANGED <<deploys, figure, budgets, other, process, looked>>

\* A new deploy: a server that cancelled a move for the one before may be tried again.
Deploy ==
    /\ made < MaxDeploys
    /\ made' = made + 1 /\ state' = [state EXCEPT ![made + 1] = "waits"]
    /\ refused' = {}
    /\ UNCHANGED <<wanted, given, live, back, by, place, aside, floor, move, waited, budgets, other, process, looked>>

\* Production serves a version from before, whose process may still run, as it was.
Rollback(d) ==
    /\ ~back /\ d < live /\ state[d] = "ready"
    /\ live' = d /\ back' = TRUE
    /\ limit' \in Figures /\ used' \in {u \in 0..MaxUse : u <= limit'}
    /\ floor' = aside
    /\ UNCHANGED <<wanted, made, state, given, by, place, aside, move, refused, waited, budgets, other, looked>>

(* ---- the control plane: deploys ---- *)

\* "unlocked" sees that there is room for more.
Look ==
    /\ Mode = "unlocked" /\ ~looked
    /\ wanted > aside /\ Fits(wanted) /\ ~Moving /\ state[made] = "waits"
    /\ looked' = TRUE
    /\ UNCHANGED <<wanted, deploys, figure, budgets, other, process>>

\* The app's server is handed the oldest deploy that waits, unless the app is leaving for memory.
Hand(d) ==
    /\ state[d] = "waits" /\ \A e \in Deploys : e < d => state[e] # "waits"
    /\ ForMemory => Mode = "handed"
    /\ LET \* A drain's move holds the figure the app has, and a deploy older than the one with the say has none of its own.
           keeps == (Moving /\ ~ForMemory /\ Mode # "booked") \/ d < by \/ Mode = "ignored"
           f == IF keeps THEN aside ELSE IF ForMemory THEN move.figure ELSE wanted
       IN /\ ForMemory \/ Fits(f) \/ looked
          /\ (Mode = "unlocked" /\ f > aside) => looked
          /\ given' = [given EXCEPT ![d] = f]
          /\ aside' = IF ForMemory \/ (f < aside /\ Mode # "lower-first") THEN aside ELSE f
    /\ state' = [state EXCEPT ![d] = "builds"]
    /\ by' = IF d > by THEN d ELSE by
    /\ waited' = FALSE /\ looked' = FALSE
    /\ UNCHANGED <<wanted, made, live, back, place, floor, move, refused, budgets, other, process>>

\* Its server went quiet: the deploy waits again.
Lapse(d) ==
    /\ state[d] = "builds" /\ lapses < MaxLapses
    /\ state' = [state EXCEPT ![d] = "waits"] /\ lapses' = lapses + 1
    /\ UNCHANGED <<wanted, made, given, live, back, figure, leaves, other, process, looked>>

\* The build is ready, and serves unless a newer one does or production is rolled back.
Ready(d) ==
    /\ state[d] = "builds"
    /\ state' = [state EXCEPT ![d] = "ready"]
    /\ IF d > live /\ ~back
          THEN live' = d /\ limit' = given[d] /\ floor' = given[d] /\ used' = 0
          ELSE UNCHANGED <<live, floor, process>>
    /\ aside' = IF Mode = "once" /\ ~Moving /\ live' = d /\ d = by THEN given[d] ELSE aside
    /\ UNCHANGED <<wanted, made, given, back, by, place, move, refused, waited, budgets, other, looked>>

Fail(d) ==
    /\ state[d] = "builds"
    /\ state' = [state EXCEPT ![d] = "failed"]
    /\ UNCHANGED <<wanted, made, given, live, back, figure, budgets, other, process, looked>>

\* The report of deploy d, again or for the first time, or a look at what ended: d is live, and its figure is set aside.
Settle(d) ==
    /\ state[d] = "ready" /\ Mode # "once"
    /\ (d = by /\ d = live) \/ Mode = "late"
    /\ ~Moving \/ Mode = "booked"
    /\ aside # given[d]
    /\ aside' = given[d]
    /\ UNCHANGED <<wanted, deploys, by, place, floor, move, refused, waited, budgets, other, process, looked>>

(* ---- the control plane: moves ---- *)

\* The newest deploy waits, and the app's server has no room for what it wants.
Short == state[made] = "waits" /\ ~Fits(wanted)
Target(s) == s # place /\ HasRoom(s, wanted) /\ (s \notin refused \/ Mode = "again")

BookForMemory ==
    /\ ~Moving /\ Short
    /\ \E s \in Servers : Target(s) /\ move' = [to |-> s, figure |-> wanted, memory |-> TRUE, another |-> TRUE]
    /\ UNCHANGED <<wanted, deploys, by, place, aside, floor, refused, waited, budgets, other, process, looked>>

\* What another server will hold the app to, when it gets one for another cause than memory: what it has, or the
\* default, which may be more or less than that, where the agent takes no figures or there is no room for more.
There == {aside, Default}

BookForDrain(s, f) ==
    /\ ~Moving /\ leaves < MaxLeaves /\ leaves' = leaves + 1
    /\ s # place /\ f \in There /\ HasRoom(s, f)
    /\ move' = [to |-> s, figure |-> f, memory |-> FALSE, another |-> f # aside]
    /\ UNCHANGED <<wanted, deploys, by, place, aside, floor, refused, waited, lapses, other, process, looked>>

Cancel ==
    /\ Moving
    /\ refused' = IF ForMemory THEN refused \cup {move.to} ELSE refused
    /\ move' = NoMove
    /\ UNCHANGED <<wanted, deploys, by, place, aside, floor, waited, budgets, other, process, looked>>

\* The app is on server s now. Another figure than it had is from then on the figure of every deploy handed out before,
\* so that no report and no later look brings back what one of them was handed out with, and the say stays where it is.
\* Room that a move for memory found waits for its deploy; another figure that comes with a later server gives it up, and
\* the deploy looks again from there.
Lands(s, f, another) ==
    /\ place' = s /\ aside' = f
    /\ given' = IF another /\ Mode # "restored" /\ ~(Mode = "returned" /\ ForMemory)
                    THEN [d \in Deploys |-> IF given[d] = 0 THEN 0 ELSE f] ELSE given
    /\ floor' = IF another THEN f ELSE floor
    /\ waited' = (ForMemory \/ (waited /\ ~another))
    /\ UNCHANGED by

\* The app is on the target with what was booked there, and its process starts there with what the agent is told.
Switch ==
    /\ Moving /\ move' = NoMove
    /\ Lands(move.to, move.figure, move.another)
    /\ UNCHANGED <<wanted, made, state, live, back, refused, budgets, other, looked>>
    /\ limit' = Told' /\ used' = 0

\* The app's server failed: the app starts on another, with one of those figures. An app that a move holds room for waits
\* until the move has ended.
Failover(s, f) ==
    /\ ~Moving /\ leaves < MaxLeaves /\ leaves' = leaves + 1
    /\ s # place /\ f \in There /\ HasRoom(s, f)
    /\ Lands(s, f, f # aside)
    /\ UNCHANGED <<wanted, made, state, live, back, move, refused, lapses, other, looked>>
    /\ limit' = Told' /\ used' = 0

(* ---- the agent ---- *)

Raise ==
    /\ limit < Told /\ limit' = Told
    /\ UNCHANGED <<wanted, deploys, figure, budgets, other, used, looked>>

Lower ==
    /\ limit > Told /\ (used < Told \/ Mode = "squeeze")
    /\ limit' = Told
    /\ UNCHANGED <<wanted, deploys, figure, budgets, other, used, looked>>

\* The process uses more or less, up to what it is held to.
Use(u) ==
    /\ u # used /\ u <= limit /\ u <= MaxUse /\ used' = u
    /\ UNCHANGED <<wanted, deploys, figure, budgets, other, limit, looked>>

\* It crashed, or woke.
StartAgain ==
    /\ limit' = Told /\ used' = 0
    /\ UNCHANGED <<wanted, deploys, figure, budgets, other, looked>>

(* ---- the other app ---- *)

OtherTakes(s, f) ==
    /\ \/ other.on = Nowhere /\ HasRoom(s, f)
       \/ other.on = s /\ f > other.figure /\ HasRoom(s, f - other.figure)
    /\ other' = [on |-> s, figure |-> f]
    /\ UNCHANGED <<wanted, deploys, figure, budgets, process, looked>>

OtherGoes ==
    /\ other.on \in Servers
    /\ other' = [on |-> Gone, figure |-> 0]
    /\ UNCHANGED <<wanted, deploys, figure, budgets, process, looked>>

Next ==
    \/ \E f \in Figures : Set(f) \/ Use(f - 1) \/ Use(f)
    \/ Deploy \/ Look
    \/ \E d \in Deploys : Rollback(d) \/ Hand(d) \/ Lapse(d) \/ Ready(d) \/ Fail(d) \/ Settle(d)
    \/ BookForMemory \/ Cancel \/ Switch
    \/ Raise \/ Lower \/ StartAgain
    \/ \E s \in Servers, f \in Figures : BookForDrain(s, f) \/ Failover(s, f) \/ OtherTakes(s, f)
    \/ OtherGoes

\* What a person does, a lease that lapses, a drain, a failed server, a cancelled move, what a process uses and the other
\* app are never owed. Everything else happens once it can.
Fairness ==
    /\ \A d \in Deploys : WF_vars(Hand(d)) /\ WF_vars(Ready(d) \/ Fail(d)) /\ WF_vars(Settle(d))
    /\ WF_vars(BookForMemory) /\ WF_vars(Switch)
    /\ WF_vars(Raise) /\ WF_vars(Lower)

Spec == Init /\ [][Next]_vars /\ Fairness

(* ---- what must hold ---- *)

\* No server has promised more than it has, counting what is set aside and what moves have booked.
RoomKept == \A s \in Servers : Promised(s) <= Cap[s]

\* A change of figure never stops the live version: its process is held to no less than it uses.
NeverStopped == used <= limit

\* No less is set aside for the app than its live version went live with. A version rolled back to has what production
\* had then, and one that got another server since, with another figure, has that.
NeverLess == aside >= floor

\* An agent is never told to hold the live version to more than is set aside.
ToldWithin == Told <= aside

\* What is set aside changes on the app's server only as a deploy is handed out, or to the figure of the deploy that
\* has the say, once it is live: no report of an older one changes it.
NewestDecides ==
    [][(aside' # aside /\ place' = place /\ given' = given) => (live = by /\ aside' = given[by])]_vars

\* A deploy gets the figure the setting says as it is handed out, unless a move holds room for the app then or the
\* deploy is older than the one with the say. A move for memory books that figure.
SettingApplies ==
    [][/\ \A d \in Deploys : (state[d] = "waits" /\ state'[d] = "builds" /\ ~Moving /\ d >= by) => given'[d] = wanted
       /\ (~Moving /\ move'.memory) => move'.figure = wanted]_vars

\* A server is passed over only for the deploy whose move for memory it cancelled: any newer one may try it again.
RefusesOneDeploy ==
    [][IF made' # made
          THEN refused' = {}
          ELSE refused' = refused \/ (ForMemory /\ refused' = refused \cup {move.to})]_vars

\* The room a move for memory found stays set aside until its deploy is handed out, or a change of
\* server sets another figure aside.
RoomWaits == [][(waited /\ waited') => aside' >= aside]_vars

\* Where the newest deploy ends: live, with its figure set aside and its process held to exactly that; failed; ready
\* behind a rollback, the version that serves held to no less than production has; or waiting, with no server that has
\* room but those that cancelled a move for it.
Rests ==
    /\ ~Moving
    /\ \/ live = made /\ aside = given[made] /\ limit = given[made]
       \/ state[made] = "failed"
       \/ state[made] = "ready" /\ back /\ limit >= aside
       \/ Short /\ \A s \in Servers \ {place} : HasRoom(s, wanted) => s \in refused

\* Once nobody changes the setting (deploys, drains and failures end by themselves), it comes to rest there.
ComesToRest == <>[][UNCHANGED wanted]_wanted => <>[]Rests

\* A process comes to be held to what the agent is told, unless it uses that much or more.
HeldInTime == limit # Told ~> (limit = Told \/ used >= Told)
=============================================================================
