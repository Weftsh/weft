---------------------------- MODULE ClaimPlaces ----------------------------
(***************************************************************************)
(* Agents' claims that ask the database in a share of its connections      *)
(* (decision 1412, `crates/adapters/postgres/src/places.rs`), beside       *)
(* `HeldClaim.tla`, which has one claim that never waits for a connection. *)
(*                                                                         *)
(* A claim arrives, has its key checked, subscribes to its team's changes  *)
(* and takes its server's spot from an older claim. Then it looks: it      *)
(* reads the store, and asks more under its team's lock, which stands for  *)
(* whatever else it waits for on its way (GitHub, a bucket). For all that  *)
(* it asks in a row up to the lock it has a place of the share, asked for  *)
(* in line and given back with the last answer, so none is held while a    *)
(* claim waits for a lock, for GitHub or for a change. What it asks under  *)
(* the lock it asks without a place, past the share: who waits for that    *)
(* lock would else wait for everybody in line for a place as well. Of      *)
(* the claims that have asked nothing yet one alone is in line, the others *)
(* at the door: what is begun waits behind one that is not, however many   *)
(* there are. A look that finds nothing new waits for one with the spot,   *)
(* and looks again. Its hold may run out at any moment, and nothing relies *)
(* on that. An agent answered claims again.                                *)
(*                                                                         *)
(* What else a server repeats (decision 1416) is in the same share, with a *)
(* door of its own: of the `Reports` that have asked nothing yet one alone *)
(* is in line too. So a new claim waits behind one new report, however     *)
(* many are sent. A report does at most what a claim does. It also takes a *)
(* place of the control plane's loops where one is free, `Lent` of them,   *)
(* which claims never do, and nothing relies on that.                      *)
(*                                                                         *)
(* Of the claims at the door the next is the first whose team changed while *)
(* it waited there (issue 1532), and after one that went past others so    *)
(* the first of all: who waits is never passed twice in a row. `Quiet` are *)
(* the claims of teams where nothing changes, and a team may change without *)
(* end in ways no agent's table shows (`Stir`).                            *)
(*                                                                         *)
(* A control plane that stops wakes every claim and lets all of them past  *)
(* the share: each looks once more at most, and is answered.               *)
(*                                                                         *)
(* Mode "each": as above. The naive versions: "holds" keeps its place from *)
(* what it asks first until it is answered, "after" subscribes once it has *)
(* looked, as one might who waits for a place first, "any" gives a free    *)
(* place to whichever claim, not to the first in line, "lines" gets in     *)
(* line for a place with the lock in hand, "past" has reports get in line  *)
(* past any door, "turns" has claims leave the door as they came, whatever *)
(* changed, and "news" has one with news always go first.                  *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    Claims,     \* who claims, each one claim after another
    Reports,    \* those of them that are what else a server repeats, one after another
    Quiet,      \* the claims of teams where nothing changes
    Stirs,      \* whether the others' team changes without end too, in ways that no table shows
    Server,     \* each one's server: two of one server are its agent and a copy of it
    Places,     \* how many of the connections claims may have at once
    Lent,       \* how many the loops may have, which a report takes too
    MaxNews,    \* how many changes of the team the model makes
    Mode

VARIABLES
    news,       \* changes in the store
    heard,      \* those announced: the counter that held claims watch
    pc,         \* each claim: "away", "door", "asks", "runs", "wants" (the lock), "waits" (for a change)
    part,       \* what it is at: 0 its key's check, 1 its look at the store, 2 what it asks under the lock
    known,      \* the changes in the table its agent has
    read,       \* the changes its look found
    sub,        \* the counter it recorded
    has,        \* the claims that have a place
    lent,       \* those of them whose place is the loops'
    door,       \* those that have had none yet, in the order they arrived
    line,       \* those that ask for one, in the order they asked
    fresh,      \* of those, the ones that came in from the door
    told,       \* those at the door whose team changed since they came to it
    passed,     \* whether the last claim that left the door went past one that came before it
    run,        \* no rule reads it: how many with no news left the door in a row while one with news stood there, up to 2
    lock,       \* the claims that have the team's lock: one at most
    spot,       \* each server: the claim that looks again as something changes
    stopping

vars == <<news, heard, pc, part, known, read, sub, has, door, line, fresh, told, passed, run, lock, spot, stopping, lent>>

Servers == {Server[c] : c \in Claims}
Newest(c) == spot[Server[c]] = c

TypeOK ==
    /\ news \in 0..MaxNews /\ heard \in 0..MaxNews
    /\ pc \in [Claims -> {"away", "door", "asks", "runs", "wants", "waits"}]
    /\ part \in [Claims -> 0..2]
    /\ known \in [Claims -> 0..MaxNews] /\ read \in [Claims -> 0..MaxNews] /\ sub \in [Claims -> 0..MaxNews]
    /\ has \subseteq Claims /\ lent \subseteq has \cap Reports /\ lock \subseteq Claims
    /\ door \in Seq(Claims) /\ line \in Seq(Claims) /\ Len(door) + Len(line) <= Cardinality(Claims)
    /\ fresh \subseteq Claims /\ told \subseteq {c \in Claims \ Quiet : pc[c] = "door"} /\ passed \in BOOLEAN /\ run \in 0..2
    /\ spot \in [Servers -> Claims]
    /\ stopping \in BOOLEAN

Init ==
    /\ news = 0 /\ heard = 0
    /\ pc = [c \in Claims |-> "away"] /\ part = [c \in Claims |-> 0]
    /\ known = [c \in Claims |-> 0] /\ read = [c \in Claims |-> 0] /\ sub = [c \in Claims |-> 0]
    /\ has = {} /\ lent = {} /\ door = <<>> /\ line = <<>> /\ fresh = {} /\ told = {} /\ passed = FALSE /\ run = 0 /\ lock = {}
    /\ spot \in {s \in [Servers -> Claims] : \A of \in Servers : Server[s[of]] = of}
    /\ stopping = FALSE

(* Something of the team changes: the store first, then whoever watches the counter. *)
Write ==
    /\ news < MaxNews /\ news' = news + 1
    /\ UNCHANGED <<heard, pc, part, known, read, sub, has, door, line, fresh, told, passed, run, lock, spot, stopping, lent>>
AtTheDoor == {c \in Claims \ (Quiet \cup Reports) : pc[c] = "door"}
Announce ==
    /\ heard < news /\ heard' = heard + 1 /\ told' = AtTheDoor
    /\ UNCHANGED <<news, pc, part, known, read, sub, has, door, line, fresh, passed, run, lock, spot, stopping, lent>>
(* A change that no agent's table shows. A held claim that looks again for one goes on waiting, which is left out. *)
Stir ==
    /\ Stirs /\ told # AtTheDoor /\ told' = AtTheDoor
    /\ UNCHANGED <<news, heard, pc, part, known, read, sub, has, door, line, fresh, passed, run, lock, spot, stopping, lent>>

(* An agent claims, with the table it has or one it has just read. *)
Arrive(c) ==
    /\ pc[c] = "away" /\ ~stopping
    /\ known' = [known EXCEPT ![c] = news] \/ known' = known
    /\ pc' = [pc EXCEPT ![c] = "door"]
    /\ door' = Append(door, c)
    /\ UNCHANGED <<news, heard, part, read, sub, has, line, fresh, told, passed, run, lock, spot, stopping, lent>>

Without(c, all) == SelectSeq(all, LAMBDA other : other # c)

(* The claims and the reports have a door each, and those at one in the order they came. *)
Kind(c) == IF c \in Reports THEN Reports ELSE Claims \ Reports
AtItsDoor(c) == SelectSeq(door, LAMBDA one : one \in Kind(c))

(* Who leaves it next: the first that was told of a change, unless the last one went past others, or else the first. *)
NextAt(c) ==
    LET news1st == SelectSeq(AtItsDoor(c), LAMBDA one : one \in told)
    IN IF news1st # <<>> /\ Mode # "turns" /\ (~passed \/ Mode = "news") THEN Head(news1st) ELSE Head(AtItsDoor(c))

(* It gets in line once the one before it has its place. *)
Enter(c) ==
    /\ pc[c] = "door"
    /\ \/ stopping \/ (Mode = "past" /\ c \in Reports)
       \/ (fresh \cap Kind(c) = {} /\ c = NextAt(c))
    /\ pc' = [pc EXCEPT ![c] = "asks"]
    /\ door' = Without(c, door) /\ line' = Append(line, c) /\ fresh' = fresh \cup {c}
    /\ told' = told \ {c} /\ passed' = IF c \in Reports THEN passed ELSE c # Head(AtItsDoor(c))
    /\ run' = IF c \in Reports \/ stopping THEN run ELSE IF c \in told \/ told = {} THEN 0 ELSE IF run = 2 THEN 2 ELSE run + 1
    /\ UNCHANGED <<news, heard, part, known, read, sub, has, lock, spot, stopping, lent>>

(* The first in line has a place as soon as one is free, or without one once the control plane stops. *)
GetPlace(c) ==
    /\ pc[c] = "asks"
    /\ \/ stopping \/ c \in has
       \/ Cardinality(has \ lent) < Places /\ (Mode = "any" \/ c = Head(line))
    /\ has' = IF stopping THEN has ELSE has \cup {c}
    /\ line' = Without(c, line) /\ fresh' = fresh \ {c}
    /\ pc' = [pc EXCEPT ![c] = "runs"]
    /\ UNCHANGED <<news, heard, part, known, read, sub, door, told, passed, run, lock, spot, stopping, lent>>

(* Or one of the loops', if it is a report. When they have one free is theirs to say. *)
Lend(c) ==
    /\ pc[c] = "asks" /\ c \in Reports \ has /\ ~stopping /\ Cardinality(lent) < Lent
    /\ has' = has \cup {c} /\ lent' = lent \cup {c}
    /\ line' = Without(c, line) /\ fresh' = fresh \ {c}
    /\ pc' = [pc EXCEPT ![c] = "runs"]
    /\ UNCHANGED <<news, heard, part, known, read, sub, door, told, passed, run, lock, spot, stopping>>

GivesBack(c) ==
    LET kept == IF Mode = "holds" /\ pc'[c] # "away" THEN {} ELSE {c} IN has' = has \ kept /\ lent' = lent \ kept

(* What a claim that is answered recorded is gone. *)
Forgets(c) == read' = [read EXCEPT ![c] = 0] /\ sub' = [sub EXCEPT ![c] = 0] /\ part' = [part EXCEPT ![c] = 0]

(* Its key is good. It subscribes, and takes its server's spot, before it reads anything. *)
Subscribe(c) ==
    /\ pc[c] = "runs" /\ part[c] = 0
    /\ sub' = [sub EXCEPT ![c] = heard]
    /\ spot' = [spot EXCEPT ![Server[c]] = c]
    /\ part' = [part EXCEPT ![c] = 1]
    /\ UNCHANGED <<news, heard, pc, known, read, has, door, line, fresh, told, passed, run, lock, stopping, lent>>

(* The first half of its look is answered. It read the store, and the claim wants the lock next. *)
Read(c) ==
    /\ pc[c] = "runs" /\ part[c] = 1
    /\ read' = [read EXCEPT ![c] = news]
    /\ pc' = [pc EXCEPT ![c] = "wants"] /\ part' = [part EXCEPT ![c] = 2]
    /\ GivesBack(c)
    /\ UNCHANGED <<news, heard, known, sub, door, line, fresh, told, passed, run, lock, spot, stopping>>

(* It has the lock, and asks what it asks under it at once, without a place. *)
Lock(c) ==
    /\ pc[c] = "wants" /\ lock = {}
    /\ lock' = lock \cup {c}
    /\ IF Mode = "lines"
       THEN pc' = [pc EXCEPT ![c] = "asks"] /\ line' = Append(line, c)
       ELSE pc' = [pc EXCEPT ![c] = "runs"] /\ line' = line
    /\ UNCHANGED <<news, heard, part, known, read, sub, has, door, fresh, told, passed, run, spot, stopping, lent>>

(* The second is, and the look is over: the claim is answered, or waits for a change. *)
Looked(c) ==
    /\ pc[c] = "runs" /\ part[c] = 2
    /\ lock' = lock \ {c}
    /\ IF stopping \/ read[c] > known[c]
       THEN pc' = [pc EXCEPT ![c] = "away"] /\ Forgets(c)
       ELSE /\ pc' = [pc EXCEPT ![c] = "waits"]
            /\ sub' = IF Mode = "after" THEN [sub EXCEPT ![c] = heard] ELSE sub
            /\ UNCHANGED <<read, part>>
    /\ GivesBack(c)
    /\ UNCHANGED <<news, heard, known, door, line, fresh, told, passed, run, spot, stopping>>

(* Something changed: the server's newest claim looks again, watching from there. *)
Wake(c) ==
    /\ pc[c] = "waits" /\ Newest(c) /\ (heard > sub[c] \/ stopping)
    /\ sub' = [sub EXCEPT ![c] = heard]
    /\ pc' = [pc EXCEPT ![c] = "asks"] /\ part' = [part EXCEPT ![c] = 1]
    /\ line' = Append(line, c)
    /\ UNCHANGED <<news, heard, known, read, has, door, fresh, told, passed, run, lock, spot, stopping, lent>>

(* One whose spot was taken is answered as the control plane stops, without another look. *)
LetGo(c) ==
    /\ pc[c] = "waits" /\ ~Newest(c) /\ stopping
    /\ pc' = [pc EXCEPT ![c] = "away"] /\ Forgets(c) /\ GivesBack(c)
    /\ UNCHANGED <<news, heard, known, door, line, fresh, told, passed, run, lock, spot, stopping>>

RunsOut(c) ==
    /\ pc[c] = "waits"
    /\ pc' = [pc EXCEPT ![c] = "away"] /\ Forgets(c) /\ GivesBack(c)
    /\ UNCHANGED <<news, heard, known, door, line, fresh, told, passed, run, lock, spot, stopping>>

Stop ==
    /\ ~stopping /\ stopping' = TRUE
    /\ UNCHANGED <<news, heard, pc, part, known, read, sub, has, door, line, fresh, told, passed, run, lock, spot, lent>>

Rest == stopping /\ news = MaxNews /\ heard = news /\ (\A c \in Claims : pc[c] = "away") /\ UNCHANGED vars

Next ==
    \/ Write \/ Announce \/ Stir \/ Stop \/ Rest
    \/ \E c \in Claims :
        Arrive(c) \/ Enter(c) \/ GetPlace(c) \/ Lend(c) \/ Subscribe(c) \/ Read(c) \/ Lock(c) \/ Looked(c) \/ Wake(c) \/ LetGo(c) \/ RunsOut(c)

(* Fair to what the control plane does, and to no agent, no hold and no stop. Who has the lock next is as fair, and so is
   each door: that one of the reports gets in line is no turn of a claim's. *)
Fairness ==
    /\ WF_vars(Announce)
    /\ WF_vars(\E c \in Claims : GetPlace(c))
    /\ \A c \in Claims :
        /\ WF_vars(Enter(c)) /\ WF_vars(Subscribe(c)) /\ WF_vars(Read(c)) /\ SF_vars(Lock(c)) /\ WF_vars(Looked(c)) /\ WF_vars(Wake(c)) /\ WF_vars(LetGo(c))

Spec == Init /\ [][Next]_vars /\ Fairness

(* No more claims have a place than there are, one that has a place is asking the database, and who asks without one has
   the lock: one claim at most is past the share. *)
ShareKept == Cardinality(has \ lent) <= Places /\ Cardinality(lent) <= Lent
OnlyWhileItRuns == \A c \in has : pc[c] = "runs"
RunsInAPlace == \A c \in Claims : pc[c] = "runs" => c \in has \/ c \in lock \/ stopping
OneInLineIsNew == (\A c \in fresh : fresh \cap Kind(c) = {c}) \/ stopping
OneHasTheLock == Cardinality(lock) <= 1 /\ \A c \in lock : part[c] = 2
(* Whoever waits for the lock waits for one that asks the database, never for the line. *)
WhoHasTheLockIsInNoLine == \A c \in lock : pc[c] = "runs"

(* However long a claim waited for its place, it never sleeps through a change made after it read. *)
NeverSleepsOnNews == \A c \in Claims : (pc[c] = "waits" /\ news > read[c]) => heard > sub[c] \/ heard < news

(* A claim that found nothing new is held, and looks again only once something changed. *)
HeldForNews ==
    [][\A c \in Claims :
        /\ (pc[c] = "runs" /\ pc'[c] = "away") => (read[c] > known[c] \/ stopping)
        /\ (pc[c] = "waits" /\ pc'[c] = "asks") => (heard > sub[c] \/ stopping)]_vars
(* One whose spot a newer one took never does. *)
OnlyTheNewestLooksAgain == [][\A c \in Claims : (pc[c] = "waits" /\ pc'[c] = "asks") => Newest(c)]_vars
TheNewestHasTheSpot == [][\A c \in Claims : (part[c] = 0 /\ part'[c] = 1) => spot'[Server[c]] = c]_vars

(* A claim whose team changed while it waits at the door waits for one of a team where nothing did, never for two in a row. *)
NewsGoesFirst == run <= 1

(* Each claim that asks for a place has one in the end, whatever the others do. *)
EachHasItsPlace == \A c \in Claims : (pc[c] \in {"door", "asks"}) ~> (pc[c] = "runs")
(* A change reaches the claim that waits for one, unless a newer one took its spot. *)
EveryChangeSeen == \A c \in Claims : (pc[c] = "waits" /\ news > known[c]) ~> (pc[c] = "away" \/ ~Newest(c))
(* And a control plane that stops has answered every claim in the end. *)
AllAnswered == stopping ~> (\A c \in Claims : pc[c] = "away")
=============================================================================
