---------------------------- MODULE SpreadMemory ----------------------------
(***************************************************************************)
(* How much memory a production has set aside on each server it is spread  *)
(* over, and how that changes as it is deployed (decisions 1028 and 0257;  *)
(* crates/application/src/{builds,builds_end,moving}.rs, the pool's lock   *)
(* and the steps of a spread in crates/adapters/postgres/src/{pool,        *)
(* spreads}.rs, `fail_over` in moves.rs beside them, and what a server is  *)
(* told in bins/control-plane/src/http/routing_memory.rs).                 *)
(* AppMemory.tla holds the home alone, and its words are used here.        *)
(*                                                                         *)
(* A deploy is handed to the home with the figure the setting says then,   *)
(* which may be any. In that one step the home has no less than that, and  *)
(* each spread that starts or serves no less than the home. A spread whose *)
(* server has no room for it, or whose older agent holds it to less, ends: *)
(* at once while it starts, by leaving while it serves (Transitions in     *)
(* Spreads.tla). Once the deploy is live the home and all of those get its *)
(* figure in one step (Settle), which is owed. A spread that is leaving    *)
(* keeps what it has. One that starts has what its home has then.          *)
(*                                                                         *)
(* With no room at the home for the figure of a deploy that waits, the     *)
(* home may move to a server that has it, the figure booked there, and no  *)
(* deploy is handed out until that move has ended.                         *)
(*                                                                         *)
(* The home may move, for that or a drain, or fail, and the app has        *)
(* another figure on its new server: that is then the figure of every      *)
(* deploy handed out before, the say stays where it is, and the spreads    *)
(* keep theirs until the next deploy. `own` says that the figure of the    *)
(* deploy with the say, `by`, is its own and did not come with a server.   *)
(* Only then may Settle lower a spread, or a server be told that figure    *)
(* (Told).                                                                 *)
(*                                                                         *)
(* An agent from before figures holds production to the default, whatever  *)
(* it is told, until it is updated.                                        *)
(*                                                                         *)
(* Mode is "careful", or a naive version the checks must catch:            *)
(*   apart     the spreads get more in a later step than the home          *)
(*   stays     a spread without room goes on serving with less             *)
(*   shrinks   the spreads get less as the deploy is handed out            *)
(*   leftover  only the home gets less once the deploy is live             *)
(*   landed    the figure that came with the home's new server is set      *)
(*             aside for the spreads too, with no deploy                   *)
(*   told      a server is told the live deploy's figure only while more   *)
(*             than that is set aside at the home                          *)
(*   keeps     the mark stays when the home's new server gives less        *)
(*   forgets   a deploy with a figure of its own does not set the mark     *)
(*             again                                                       *)
(*   hears     a server is told the figure that came with the home's new   *)
(*             server, which is not the deploy's own                       *)
(*   ends      a deploy that needs more ends a spread that has room for it *)
(*   serves    once the deploy is live, a spread that starts is passed by  *)
(*   returned  the switch of a move for memory leaves the figure and the   *)
(*             mark of the deploy with the say as they were                *)
(*                                                                         *)
(* Left out: what AppMemory.tla has of the home, so which servers          *)
(* cancelled a move for memory (MaxMoves bounds those here), what a        *)
(* process is held to and uses, and reports that come late or twice        *)
(* (Settle takes any of them, by `by`); a deploy not handed out yet, which *)
(* waits as one not made does; a failed server that is not the home, whose *)
(* spread is dropped as one that starts ends; which server a spread or a   *)
(* failover goes to, so any with room is taken, a serving spread's or not; *)
(* and how names, certificates and routers follow a spread (Spreads.tla).  *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Servers,
    First,       \* the home at first
    Start,       \* the figures the app may have at first: 512, or what an earlier deploy gave it
    Older,       \* the servers whose agent takes no figures at first
    Cap,         \* the memory each server has
    MaxFigure,   \* the figures are 1..MaxFigure
    MaxDeploys,  \* deploys, the one live at first included
    MaxMoves,    \* moves booked, for a drain or for memory
    MaxFailures, MaxLapses,
    Mode

Figures == 1..MaxFigure
Deploys == 1..MaxDeploys
Default == 2                    \* the 512 MB of a production that sets nothing
Nowhere == "nowhere"
Gone == "gone"
NoMove == [to |-> Nowhere, figure |-> 0, memory |-> FALSE]

VARIABLES
    state,      \* state[d]: "waits" (or is not made yet), "builds", "ready" or "failed"
    given,      \* given[d]: the figure of d while it builds or is live, or 0
    live,       \* the deploy that serves
    back,       \* a person rolled back: no deploy goes live by itself since
    by,         \* the deploy that has the say over the figure: the newest one handed out, whatever moves the home
    own,        \* its figure is its own, or no other has come with a server since
    home,       \* the server the app is placed on
    phase,      \* phase[s]: the app's spread on s
    aside,      \* aside[s]: what is set aside for the app on s, as its home or for its spread
    move,       \* the home's move that holds room: its target, the figure booked there, and whether it is for memory
    older,      \* the servers whose agent takes no figures
    other,      \* another app: where it is, and what is set aside for it
    word,       \* what happened, for the claims alone, so that `own` or `by` written wrongly breaks them: the newest
                \* deploy handed out, or 0 where another figure came with a server since the last one with its own
    moves, failures, lapses

deploys == <<state, given, live, back>>
budgets == <<moves, failures, lapses>>
vars == <<deploys, by, own, word, home, phase, aside, move, older, other, budgets>>

TypeOK ==
    /\ state \in [Deploys -> {"waits", "builds", "ready", "failed"}]
    /\ given \in [Deploys -> 0..MaxFigure]
    /\ live \in Deploys /\ by \in Deploys /\ back \in BOOLEAN /\ own \in BOOLEAN
    /\ word \in 0..MaxDeploys
    /\ home \in Servers /\ phase[home] = "none"
    /\ phase \in [Servers -> {"none", "starting", "serving", "leaving"}]
    /\ aside \in [Servers -> 0..MaxFigure]
    /\ \A s \in Servers : aside[s] = 0 <=> (s # home /\ phase[s] = "none")
    /\ move \in {NoMove} \cup [to : Servers, figure : Figures, memory : BOOLEAN]
    /\ older \subseteq Servers
    /\ other \in [on : Servers \cup {Nowhere, Gone}, figure : 0..MaxFigure]
    /\ moves \in 0..MaxMoves /\ failures \in 0..MaxFailures /\ lapses \in 0..MaxLapses

Init ==
    /\ state = [d \in Deploys |-> IF d = 1 THEN "ready" ELSE "waits"]
    /\ live = 1 /\ by = 1 /\ back = FALSE /\ own = TRUE /\ word = 1
    /\ home = First /\ phase = [s \in Servers |-> "none"]
    /\ \E f \in Start :
          /\ aside = [s \in Servers |-> IF s = First THEN f ELSE 0]
          /\ given = [d \in Deploys |-> IF d = 1 THEN f ELSE 0]
    /\ move = NoMove /\ older = Older /\ other = [on |-> Nowhere, figure |-> 0]
    /\ moves = 0 /\ failures = 0 /\ lapses = 0

Moving == move # NoMove
ForMemory == Moving /\ move.memory
Counts(s) == phase[s] \in {"starting", "serving"}
Max(a, b) == IF a > b THEN a ELSE b

\* What server s has promised: set aside for the apps on it, and booked by a move onto it.
Promised(s) ==
    aside[s] + (IF move.to = s THEN move.figure ELSE 0) + (IF other.on = s THEN other.figure ELSE 0)
\* Whether what the app has on s may become f.
Fits(s, f) == f <= aside[s] \/ Promised(s) - aside[s] + f <= Cap[s]
\* What a figure is on server s.
On(s, f) == IF s \in older THEN Default ELSE f

\* The live deploy's own figure is the one that counts.
Decides == live = by /\ own
\* What server s holds the app to: an older agent to the default, another to what it is told. That is never more than is
\* set aside there: a spread may be leaving with less than its home was given since.
Told(s) ==
    IF s \in older THEN Default
    ELSE IF /\ Decides \/ (Mode = "hears" /\ live = by)
            /\ given[by] < aside[s] /\ (Mode = "told" => aside[home] > given[by]) THEN given[by]
    ELSE aside[s]

\* The figures `g` without those that say nothing any more: of deploys that neither build nor serve.
Kept(g) == [d \in Deploys |-> IF state'[d] = "builds" \/ d = live' THEN g[d] ELSE 0]

(* ---- deploys ---- *)

\* Every spread that starts or serves has no less than `f` after this, or ends.
Raised(f) ==
    LET enough(s) == On(s, f) >= f /\ Fits(s, f)
        ends(s) == Counts(s) /\ aside[s] < f /\ (~enough(s) \/ Mode = "ends") /\ Mode # "stays"
    IN /\ phase' = [s \in Servers |-> IF ends(s) THEN IF phase[s] = "serving" THEN "leaving" ELSE "none" ELSE phase[s]]
       /\ aside' = [s \in Servers |->
              CASE s = home -> Max(aside[s], f)
                [] ends(s) -> IF phase[s] = "serving" THEN aside[s] ELSE 0
                [] Counts(s) /\ aside[s] < f /\ enough(s) -> f
                [] OTHER -> aside[s]]

\* The home is handed the oldest deploy that waits, the setting being `f`, unless it is leaving for memory. While a
\* drain's move holds room, and for a deploy older than the one with the say, that is what the home has, and nothing
\* changes on any server.
Hand(d, f) ==
    /\ ~ForMemory
    /\ state[d] = "waits" /\ \A e \in Deploys : e < d => state[e] # "waits"
    /\ state' = [state EXCEPT ![d] = "builds"]
    /\ by' = Max(d, by)
    /\ IF Moving \/ d < by
          THEN /\ given' = [given EXCEPT ![d] = aside[home]]
               /\ word' = (IF word = 0 THEN 0 ELSE Max(d, word))
               /\ UNCHANGED <<own, phase, aside>>
          ELSE LET mine == On(home, f)
                   all == Max(aside[home], mine)
               IN /\ Fits(home, all)
                  /\ given' = [given EXCEPT ![d] = mine] /\ own' = (own \/ Mode # "forgets") /\ word' = d
                  /\ CASE Mode = "apart" -> aside' = [aside EXCEPT ![home] = all] /\ UNCHANGED phase
                       [] Mode = "shrinks" /\ mine < aside[home] ->
                              /\ aside' = [s \in Servers |-> IF Counts(s) THEN On(s, mine) ELSE aside[s]]
                              /\ UNCHANGED phase
                       [] OTHER -> Raised(all)
    /\ UNCHANGED <<live, back, home, move, older, other, budgets>>

\* "apart" alone: the spreads follow the home.
Follow ==
    /\ Mode = "apart" /\ own /\ ~Moving
    /\ \E s \in Servers : Counts(s) /\ aside[s] < aside[home]
    /\ Raised(aside[home])
    /\ UNCHANGED <<deploys, by, own, word, home, move, older, other, budgets>>

\* The build is ready, and serves unless a newer one does or production is rolled back.
Ready(d) ==
    /\ state[d] = "builds" /\ state' = [state EXCEPT ![d] = "ready"]
    /\ live' = IF d > live /\ ~back THEN d ELSE live
    /\ given' = Kept(given)
    /\ UNCHANGED <<back, by, own, word, home, phase, aside, move, older, other, budgets>>

\* It failed, or its server went quiet and it waits again.
Stops(d) ==
    /\ state[d] = "builds"
    /\ \/ state' = [state EXCEPT ![d] = "failed"] /\ UNCHANGED lapses
       \/ state' = [state EXCEPT ![d] = "waits"] /\ lapses < MaxLapses /\ lapses' = lapses + 1
    /\ UNCHANGED <<live, back, by, own, word, home, phase, aside, move, older, other, moves, failures>>
    /\ given' = Kept(given)

\* Production serves a version from before, with what is set aside now.
Rollback(d) ==
    /\ ~back /\ d < live /\ state[d] = "ready"
    /\ live' = d /\ back' = TRUE
    /\ UNCHANGED <<state, by, own, word, home, phase, aside, move, older, other, budgets>>
    /\ given' = Kept([given EXCEPT ![d] = aside[home]])

\* The live deploy's own figure is set aside at the home, and on every spread that has more.
Settle ==
    /\ ~Moving /\ (Decides \/ (Mode = "landed" /\ live = by))
    /\ aside' = [s \in Servers |->
           IF s = home \/ (Counts(s) /\ aside[s] > On(s, given[by]) /\ Mode # "leftover"
                              /\ ~(Mode = "serves" /\ phase[s] = "starting"))
              THEN On(s, given[by]) ELSE aside[s]]
    /\ aside' # aside
    /\ UNCHANGED <<deploys, by, own, word, home, phase, move, older, other, budgets>>

(* ---- the home gets another server ---- *)

\* What the app may have as its home on server s: what it has, or the default where that is less or the agent is older.
There(s) == IF s \in older \/ aside[home] > Default THEN {On(s, aside[home]), Default} ELSE {aside[home]}

\* The home is on server s now with f, and a spread that served there is the home. A figure the app did not have, or
\* that an older agent holds it to, is from then on that of every deploy handed out before.
\* On an older agent the figure of the deploy with the say alone is asked about, as in the code (`Say::landed`), which
\* keeps no other. That is enough: `own` speaks of that deploy, and by `Decides` no other's figure lowers a spread or is
\* told to a server. Where it has `f` itself the home has as much as before, so a live deploy from before it that was
\* given less still has no less, and goes on with what is set aside. A say whose deploy came to nothing (0) is never
\* live, so its mark decides nothing.
Lands(s, f) ==
    LET another == /\ f # aside[home] \/ (s \in older /\ given[by] \notin {0, f})
                   /\ ~(Mode = "returned" /\ ForMemory)
    IN
    /\ home' = s
    /\ phase' = [phase EXCEPT ![s] = "none"]
    /\ aside' = [aside EXCEPT ![home] = 0, ![s] = f]
    /\ given' = IF another THEN [d \in Deploys |-> IF given[d] = 0 THEN 0 ELSE f] ELSE given
    /\ own' = (own /\ ~(another /\ (Mode = "keeps" => f > aside[home])))
    \* Not `another`, which is the rule's: written wrongly there, it must not be wrong here too. While `word` is a deploy
    \* it is the one with the say, so this reads no `by`.
    /\ word' = (IF f # aside[home] \/ (s \in older /\ word # 0 /\ given[word] \notin {0, f}) THEN 0 ELSE word)
    /\ UNCHANGED <<state, live, back, by, older, other, lapses>>

\* A drain moves the home, never onto a server that has a spread of it.
Book(s, f) ==
    /\ ~Moving /\ moves < MaxMoves /\ moves' = moves + 1
    /\ s # home /\ phase[s] = "none" /\ f \in There(s) /\ Fits(s, f)
    /\ move' = [to |-> s, figure |-> f, memory |-> FALSE]
    /\ UNCHANGED <<deploys, by, own, word, home, phase, aside, older, other, failures, lapses>>

\* A deploy waits that wants `f`, more than the home has or has room for: the home moves to a server that has the room,
\* takes figures and runs no spread of the app. A home with an older agent refuses no deploy, so none waits for room there.
\* A deploy that waits may not be made yet, so any will do.
BookForMemory(s, f) ==
    /\ ~Moving /\ moves < MaxMoves /\ moves' = moves + 1
    /\ \E d \in Deploys : state[d] = "waits"
    /\ ~Fits(home, On(home, f))
    /\ s # home /\ phase[s] = "none" /\ s \notin older /\ Fits(s, f)
    /\ move' = [to |-> s, figure |-> f, memory |-> TRUE]
    /\ UNCHANGED <<deploys, by, own, word, home, phase, aside, older, other, failures, lapses>>

Cancel ==
    /\ Moving /\ move' = NoMove
    /\ UNCHANGED <<deploys, by, own, word, home, phase, aside, older, other, budgets>>

Switch == Moving /\ move' = NoMove /\ Lands(move.to, move.figure) /\ UNCHANGED <<moves, failures>>

\* The home's server failed. The room of a serving spread there is the home's.
FailOver(s, f) ==
    /\ ~Moving /\ failures < MaxFailures /\ failures' = failures + 1
    /\ s # home /\ phase[s] \in {"none", "serving"} /\ f \in There(s) /\ Fits(s, f)
    /\ Lands(s, f)
    /\ UNCHANGED <<move, moves>>

(* ---- spreads, agents and the other app ---- *)

\* A spread starts with what its home has, or what an older agent holds it to where that is no less.
Spread(s) ==
    /\ ~Moving /\ s # home /\ phase[s] = "none"
    /\ On(s, aside[home]) >= aside[home] /\ Fits(s, On(s, aside[home]))
    /\ phase' = [phase EXCEPT ![s] = "starting"]
    /\ aside' = [aside EXCEPT ![s] = On(s, aside[home])]
    /\ UNCHANGED <<deploys, by, own, word, home, move, older, other, budgets>>

\* It serves; or it ends, by the autoscaler, a drain or a person; or it has left.
Steps(s) ==
    /\ \E to \in {"serving", "leaving", "none"} :
        /\ <<phase[s], to>> \in {<<"starting", "serving">>, <<"starting", "none">>, <<"serving", "leaving">>,
                                 <<"leaving", "none">>}
        /\ phase' = [phase EXCEPT ![s] = to]
        /\ aside' = [aside EXCEPT ![s] = IF to = "none" THEN 0 ELSE aside[s]]
    /\ UNCHANGED <<deploys, by, own, word, home, move, older, other, budgets>>

\* An older agent is updated: what is set aside stays.
Update(s) ==
    /\ s \in older /\ older' = older \ {s}
    /\ UNCHANGED <<deploys, by, own, word, home, phase, aside, move, other, budgets>>

\* The other app comes, takes more, or goes.
Other ==
    /\ \/ \E s \in Servers, f \in Figures :
            /\ other.on \in {Nowhere, s} /\ f > other.figure /\ Promised(s) + f - other.figure <= Cap[s]
            /\ other' = [on |-> s, figure |-> f]
       \/ other.on \in Servers /\ other' = [on |-> Gone, figure |-> 0]
    /\ UNCHANGED <<deploys, by, own, word, home, phase, aside, move, older, budgets>>

Next ==
    \/ \E d \in Deploys : (\E f \in Figures : Hand(d, f)) \/ Ready(d) \/ Stops(d) \/ Rollback(d)
    \/ Follow \/ Settle \/ Cancel \/ Switch \/ Other
    \/ \E s \in Servers : Spread(s) \/ Steps(s) \/ Update(s)
          \/ \E f \in Figures : Book(s, f) \/ BookForMemory(s, f) \/ FailOver(s, f)

\* A build ends, a move ends, and the live deploy's figure is set aside. Nothing else is owed.
Fairness ==
    /\ \A d \in Deploys : WF_vars(Ready(d) \/ Stops(d))
    /\ WF_vars(Cancel \/ Switch) /\ WF_vars(Settle) /\ WF_vars(Follow)

Spec == Init /\ [][Next]_vars /\ Fairness

(* ---- what must hold: read from `word`, never from the rule's own `own` and `by` ---- *)

\* No server has promised more than it has.
RoomKept == \A s \in Servers : Promised(s) <= Cap[s]

\* No server holds the app to more than is set aside there, an older agent's default included.
ToldWithin == \A s \in Servers : s = home \/ phase[s] # "none" => Told(s) <= aside[s]

\* Nothing that serves has less than the live version was given: the home never, and a spread unless the home got
\* another figure with a server since, and no deploy was handed out with its own after that.
NeverLess ==
    /\ aside[home] >= given[live]
    /\ word # 0 => \A s \in Servers : phase[s] = "serving" => aside[s] >= given[live]

\* What each server is told, exactly: the live deploy's figure where that is its own and less than is set aside there,
\* and else what is set aside there. Less without a deploy is as wrong as more with one.
ToldRight ==
    \A s \in Servers \ older : s = home \/ phase[s] # "none" =>
        Told(s) = IF live = word /\ given[live] < aside[s] THEN given[live] ELSE aside[s]

\* The home has less on the server it is on only when a deploy with a figure of its own is live, so the room that a move
\* for memory found is not given back by the deploy from before it.
HomeKeeps == [][(home' = home /\ aside'[home] < aside[home]) => live = word]_vars

\* A spread starts with what its home has, or an older agent holds it to. It gets more only to have what its home has,
\* and less only to have the live deploy's own figure. One that leaves, and any while a move holds room, keeps its own.
SpreadsKeep ==
    [][\A s \in Servers \ {home, home'} : phase'[s] # "none" /\ aside'[s] # aside[s] =>
          /\ ~Moving /\ phase'[s] # "leaving"
          /\ aside'[s] = IF phase[s] = "none" THEN On(s, aside[home])
                         ELSE IF aside'[s] > aside[s] THEN aside'[home] ELSE On(s, given[live])
          /\ aside'[s] < aside[s] => live = word]_vars

\* A deploy, a move or a failover ends a spread only where the home has more than the spread can get there.
EndsForRoom ==
    [][<<deploys, home, move, aside[home]>>' # <<deploys, home, move, aside[home]>> =>
          \A s \in Servers \ {home'} : phase'[s] # phase[s] =>
              /\ aside[s] < aside'[home] /\ (s \in older \/ ~Fits(s, aside'[home]))
              /\ phase'[s] = IF phase[s] = "serving" THEN "leaving" ELSE "none"]_vars

\* Less is set aside in one step: once anything of the app has less on its server, no spread that starts or serves
\* has more than the live deploy's figure.
Together ==
    [][home' = home /\ (\E s \in Servers : phase'[s] = phase[s] /\ aside'[s] < aside[s]) =>
          \A s \in Servers : Counts(s) => aside'[s] <= On(s, given[live])]_vars

\* In the end the home and every spread that serves have the live deploy's own figure, or what an older agent holds
\* it to. The setting needs no word here: it is read only as a deploy is handed out, and those come to an end.
Level ==
    <>[](live = word => /\ aside[home] = given[live]
                        /\ \A s \in Servers : phase[s] = "serving" => aside[s] = On(s, aside[home]))
=============================================================================
