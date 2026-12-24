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
(* booked again until a newer deploy is made. A drain may move the app at  *)
(* any time with the figure it has, and a deploy handed out meanwhile goes *)
(* on with that figure. A build's lease may lapse, and the deploy is       *)
(* handed out again, after a newer one too. Another app comes, takes more  *)
(* and goes, at any time.                                                  *)
(*                                                                         *)
(* A deploy that ends ready goes live, unless a newer one is, and its      *)
(* figure is set aside in a later step (Settle), for the control plane may *)
(* stop between the two: by the server's report, repeated or late, or by   *)
(* the next look. Only the deploy that has the say does that, `by`: the    *)
(* newest one handed out, or the one a move for memory was made for. While *)
(* a move holds room it waits.                                             *)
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
(*   returned     leaves the say with the deploy before when a move for    *)
(*                memory switches, so the room it moved for is given back  *)
(*                                                                         *)
(* Left out: more than one instance of the app on its server; a production *)
(* spread over several servers; the previews of several branches, which    *)
(* share one figure; agents from before this, which hold an app to 512 or  *)
(* 256 MB whatever they are told; and the moment in every deploy when the  *)
(* old and the new version run side by side, each held to its figure and   *)
(* one figure set aside for both. So are an app with nothing routed yet,   *)
(* whose target builds the deploy before the switch (UnroutedMoves); the   *)
(* steps of a move between booked and switched (Moves); a failed server,   *)
(* whose app may start elsewhere with less (ServerFailover); a promote,    *)
(* and what a deploy made after a rollback goes live as (Deploys); and the *)
(* report of a build whose lease lapsed, which the queue refuses           *)
(* (JobLease).                                                             *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Servers,
    Home,        \* where the app is at first
    Cap,         \* Cap[s]: the memory server s has
    MaxFigure,   \* the figures are 1..MaxFigure
    MaxDeploys,  \* deploys made, the one live at first included
    MaxDrains,   \* moves for another cause than memory
    MaxLapses,   \* leases that lapse
    MaxUse,      \* the most a process uses, when it may
    Mode

Figures == 1..MaxFigure
Deploys == 1..MaxDeploys
First == 2                      \* the figure the app has at first
Nowhere == "nowhere"
Gone == "gone"
NoMove == [to |-> Nowhere, figure |-> 0, memory |-> FALSE]

VARIABLES
    wanted,     \* what the project's setting says
    made,       \* the newest deploy made
    state,      \* state[d]: "none", "waits", "builds", "ready" or "failed"
    given,      \* given[d]: the figure d was last handed out with, or 0
    live,       \* the deploy that serves
    back,       \* a person rolled back: no deploy goes live by itself since
    by,         \* the deploy that has the say over the figure
    place,      \* the server the app is on
    aside,      \* what is set aside for it there
    move,       \* the move that holds room: its target, the figure booked there, whether it is for memory
    refused,    \* the servers that cancelled a move for memory since the newest deploy was made
    waited,     \* a move for memory has switched, and its deploy is still to be handed out
    drains, lapses,
    other,      \* the other app: where it is, and what is set aside for it
    limit,      \* what the live version's process is held to
    used,       \* what it uses
    looked      \* "unlocked" alone: room was seen, and is still to be set aside

deploys == <<made, state, given, live, back>>
figure == <<by, place, aside, move, refused, waited>>
process == <<limit, used>>
vars == <<wanted, deploys, figure, drains, lapses, other, process, looked>>

TypeOK ==
    /\ wanted \in Figures
    /\ made \in Deploys
    /\ state \in [Deploys -> {"none", "waits", "builds", "ready", "failed"}]
    /\ given \in [Deploys -> 0..MaxFigure]
    /\ live \in Deploys /\ by \in Deploys
    /\ back \in BOOLEAN /\ waited \in BOOLEAN /\ looked \in BOOLEAN
    /\ place \in Servers /\ aside \in Figures
    /\ move \in {NoMove} \cup [to : Servers, figure : Figures, memory : BOOLEAN]
    /\ refused \subseteq Servers
    /\ drains \in 0..MaxDrains /\ lapses \in 0..MaxLapses
    /\ other \in [on : Servers \cup {Nowhere, Gone}, figure : 0..MaxFigure]
    /\ limit \in Figures /\ used \in 0..MaxUse

Init ==
    /\ wanted = First
    /\ made = 1 /\ live = 1 /\ by = 1 /\ back = FALSE
    /\ state = [d \in Deploys |-> IF d = 1 THEN "ready" ELSE "none"]
    /\ given = [d \in Deploys |-> IF d = 1 THEN First ELSE 0]
    /\ place = Home /\ aside = First /\ move = NoMove /\ refused = {} /\ waited = FALSE
    /\ drains = 0 /\ lapses = 0
    /\ other = [on |-> Nowhere, figure |-> 0]
    /\ limit = First /\ used = 0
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
    /\ UNCHANGED <<deploys, figure, drains, lapses, other, process, looked>>

\* A new deploy: a server that cancelled a move for the one before may be tried again.
Deploy ==
    /\ made < MaxDeploys
    /\ made' = made + 1 /\ state' = [state EXCEPT ![made + 1] = "waits"]
    /\ refused' = {}
    /\ UNCHANGED <<wanted, given, live, back, by, place, aside, move, waited, drains, lapses, other, process, looked>>

\* Production serves a version from before, whose process may still run, as it was.
Rollback(d) ==
    /\ ~back /\ d < live /\ state[d] = "ready"
    /\ live' = d /\ back' = TRUE
    /\ limit' \in Figures /\ used' \in {u \in 0..MaxUse : u <= limit'}
    /\ UNCHANGED <<wanted, made, state, given, figure, drains, lapses, other, looked>>

(* ---- the control plane: deploys ---- *)

\* "unlocked" sees that there is room for more.
Look ==
    /\ Mode = "unlocked" /\ ~looked
    /\ wanted > aside /\ Fits(wanted) /\ ~Moving /\ state[made] = "waits"
    /\ looked' = TRUE
    /\ UNCHANGED <<wanted, deploys, figure, drains, lapses, other, process>>

\* The app's server is handed the oldest deploy that waits, unless the app is leaving for memory.
Hand(d) ==
    /\ state[d] = "waits" /\ \A e \in Deploys : e < d => state[e] # "waits"
    /\ ForMemory => Mode = "handed"
    /\ LET \* A drain's move holds the figure the app has, and a deploy older than the one with the say has none of its own.
           keeps == (Moving /\ ~ForMemory /\ Mode # "booked") \/ d < by
           f == IF keeps THEN aside ELSE IF ForMemory THEN move.figure ELSE wanted
       IN /\ ForMemory \/ Fits(f) \/ looked
          /\ (Mode = "unlocked" /\ f > aside) => looked
          /\ given' = [given EXCEPT ![d] = f]
          /\ aside' = IF ForMemory \/ (f < aside /\ Mode # "lower-first") THEN aside ELSE f
    /\ state' = [state EXCEPT ![d] = "builds"]
    /\ by' = IF d > by THEN d ELSE by
    /\ waited' = FALSE /\ looked' = FALSE
    /\ UNCHANGED <<wanted, made, live, back, place, move, refused, drains, lapses, other, process>>

\* Its server went quiet: the deploy waits again.
Lapse(d) ==
    /\ state[d] = "builds" /\ lapses < MaxLapses
    /\ state' = [state EXCEPT ![d] = "waits"] /\ lapses' = lapses + 1
    /\ UNCHANGED <<wanted, made, given, live, back, figure, drains, other, process, looked>>

\* The build is ready, and serves unless a newer one does or production is rolled back.
Ready(d) ==
    /\ state[d] = "builds"
    /\ state' = [state EXCEPT ![d] = "ready"]
    /\ IF d > live /\ ~back
          THEN live' = d /\ limit' = given[d] /\ used' = 0
          ELSE UNCHANGED <<live, process>>
    /\ aside' = IF Mode = "once" /\ ~Moving /\ live' = d /\ d = by THEN given[d] ELSE aside
    /\ UNCHANGED <<wanted, made, given, back, by, place, move, refused, waited, drains, lapses, other, looked>>

Fail(d) ==
    /\ state[d] = "builds"
    /\ state' = [state EXCEPT ![d] = "failed"]
    /\ UNCHANGED <<wanted, made, given, live, back, figure, drains, lapses, other, process, looked>>

\* The report of deploy d, again or for the first time, or a look at what ended: d is live, and its figure is set aside.
Settle(d) ==
    /\ state[d] = "ready" /\ Mode # "once"
    /\ (d = by /\ d = live) \/ Mode = "late"
    /\ ~Moving \/ Mode = "booked"
    /\ aside # given[d]
    /\ aside' = given[d]
    /\ UNCHANGED <<wanted, deploys, by, place, move, refused, waited, drains, lapses, other, process, looked>>

(* ---- the control plane: moves ---- *)

\* The newest deploy waits, and the app's server has no room for what it wants.
Short == state[made] = "waits" /\ ~Fits(wanted)
Target(s) == s # place /\ HasRoom(s, wanted) /\ (s \notin refused \/ Mode = "again")

BookForMemory ==
    /\ ~Moving /\ Short
    /\ \E s \in Servers : Target(s) /\ move' = [to |-> s, figure |-> wanted, memory |-> TRUE]
    /\ UNCHANGED <<wanted, deploys, by, place, aside, refused, waited, drains, lapses, other, process, looked>>

BookForDrain ==
    /\ ~Moving /\ drains < MaxDrains
    /\ \E s \in Servers \ {place} :
        HasRoom(s, aside) /\ move' = [to |-> s, figure |-> aside, memory |-> FALSE]
    /\ drains' = drains + 1
    /\ UNCHANGED <<wanted, deploys, by, place, aside, refused, waited, lapses, other, process, looked>>

Cancel ==
    /\ Moving
    /\ refused' = IF ForMemory THEN refused \cup {move.to} ELSE refused
    /\ move' = NoMove
    /\ UNCHANGED <<wanted, deploys, by, place, aside, waited, drains, lapses, other, process, looked>>

\* The app is on the target with what was booked there, and its process starts there with what the agent is told.
Switch ==
    /\ Moving
    /\ place' = move.to /\ aside' = move.figure /\ move' = NoMove
    /\ by' = IF ForMemory /\ Mode # "returned" THEN made ELSE by
    /\ waited' = (waited \/ ForMemory)
    /\ UNCHANGED <<wanted, deploys, refused, drains, lapses, other, looked>>
    /\ limit' = Told' /\ used' = 0

(* ---- the agent ---- *)

Raise ==
    /\ limit < Told /\ limit' = Told
    /\ UNCHANGED <<wanted, deploys, figure, drains, lapses, other, used, looked>>

Lower ==
    /\ limit > Told /\ (used < Told \/ Mode = "squeeze")
    /\ limit' = Told
    /\ UNCHANGED <<wanted, deploys, figure, drains, lapses, other, used, looked>>

\* The process uses more or less, up to what it is held to.
Use(u) ==
    /\ u # used /\ u <= limit /\ u <= MaxUse /\ used' = u
    /\ UNCHANGED <<wanted, deploys, figure, drains, lapses, other, limit, looked>>

\* It crashed, or woke.
StartAgain ==
    /\ limit' = Told /\ used' = 0
    /\ UNCHANGED <<wanted, deploys, figure, drains, lapses, other, looked>>

(* ---- the other app ---- *)

OtherTakes(s, f) ==
    /\ \/ other.on = Nowhere /\ HasRoom(s, f)
       \/ other.on = s /\ f > other.figure /\ HasRoom(s, f - other.figure)
    /\ other' = [on |-> s, figure |-> f]
    /\ UNCHANGED <<wanted, deploys, figure, drains, lapses, process, looked>>

OtherGoes ==
    /\ other.on \in Servers
    /\ other' = [on |-> Gone, figure |-> 0]
    /\ UNCHANGED <<wanted, deploys, figure, drains, lapses, process, looked>>

Next ==
    \/ \E f \in Figures : Set(f) \/ Use(f - 1) \/ Use(f)
    \/ Deploy \/ Look
    \/ \E d \in Deploys : Rollback(d) \/ Hand(d) \/ Lapse(d) \/ Ready(d) \/ Fail(d) \/ Settle(d)
    \/ BookForMemory \/ BookForDrain \/ Cancel \/ Switch
    \/ Raise \/ Lower \/ StartAgain
    \/ \E s \in Servers, f \in Figures : OtherTakes(s, f)
    \/ OtherGoes

\* What a person does, a lease that lapses, a drain, a cancelled move, what a process uses and the other app are never
\* owed. Everything else happens once it can.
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

\* No less is set aside for the app than its live version went live with (a version rolled back to takes what
\* production has).
NeverLess == ~back => aside >= given[live]

\* What is set aside changes on the app's server only as a deploy is handed out, or to the figure of the deploy that
\* has the say, once it is live: no report of an older one changes it.
NewestDecides ==
    [][(aside' # aside /\ place' = place /\ given' = given) => (live = by /\ aside' = given[by])]_vars

\* The room a move for memory found stays set aside until its deploy is handed out.
RoomWaits == [][(waited /\ waited') => aside' >= aside]_vars

\* Where the newest deploy ends: live, with its figure set aside and its process held to exactly that; failed; ready
\* behind a rollback; or waiting, with no server that has room but those that cancelled a move for it.
Rests ==
    /\ ~Moving
    /\ \/ live = made /\ aside = given[made] /\ limit = given[made]
       \/ state[made] = "failed"
       \/ state[made] = "ready" /\ back
       \/ Short /\ \A s \in Servers \ {place} : HasRoom(s, wanted) => s \in refused

\* Once nobody changes the setting (deploys and drains end by themselves), it comes to rest there.
ComesToRest == <>[][UNCHANGED wanted]_wanted => <>[]Rests

\* A process comes to be held to what the agent is told, unless it uses that much or more.
HeldInTime == limit # Told ~> (limit = Told \/ used >= Told)
=============================================================================
