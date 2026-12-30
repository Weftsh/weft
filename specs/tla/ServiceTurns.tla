---------------------------- MODULE ServiceTurns ----------------------------
(***************************************************************************)
(* How a service that runs takes a new password or image, on the data it   *)
(* has (issue 2488, decision 2051). `ServiceRuns` has how it is placed,    *)
(* first started and removed, `ServiceOps` its backups and restores.       *)
(*                                                                         *)
(* One service, which runs on turn 0. A change of its password or image    *)
(* raises its turn in the step that writes it, and is refused where the    *)
(* turn is not the one its asker read. The agent hears the turn with all   *)
(* else it is to run. For a higher turn than the one written beside the    *)
(* data it fetches the image next to the one in use, has the runtime stop  *)
(* the service, puts the image in place, writes the turn down and starts   *)
(* the service. Everything else in an answer (`rest`: a command, a file, a *)
(* limit) waits for the next start.                                        *)
(*                                                                         *)
(* What goes wrong, at any point: the agent stops, and the next one knows  *)
(* only what is on the disk and what runs, while the start or stop it      *)
(* asked for still comes; the container ends; an answer is an old one.     *)
(* An image may be one that can never be had. A word of the agent may come *)
(* after a later one. The agent may be one from before the turn until a   *)
(* newer one takes its place.                                              *)
(*                                                                         *)
(* Flaw is "none", or the one thing done wrong:                            *)
(* "first": the agent stops the service first and fetches the image then.  *)
(* "differs": it starts it again whenever its answer differs.              *)
(* "memory": the turn a service was started with is in memory alone.       *)
(* "trusts": an agent that finds the service running takes it to run on    *)
(* the newest turn.                                                        *)
(* "looked": where a look finds no container, it does not ask for a stop.  *)
(* "unread": a change is written whatever the turn is by then.             *)
(* "busy": a change is written with a backup or a restore in hand.         *)
(* "unnamed": the word that a service runs does not say on which turn.     *)
(* "late": the word that comes last counts, also when it is an older one.  *)
(* "waits": one that ended is not started while the image cannot be had.   *)
(* "whose": any whole image beside is taken for the one that is needed.    *)
(* "kept": one that ended starts on the password of the turn written.      *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS MaxTurn, MaxWork, MaxRest, MayBeLost, Most, Flaw

VARIABLES
    made,       \* made[t + 1]: the image and the password of turn t, each a number that rises
    lost,       \* the images that can never be had
    rest,       \* the release of Weft that writes the rest of an answer
    deleted,
    works,      \* the backups and restores there were
    inHand,     \* whether the last of them is in hand
    heard,      \* the highest turn the control plane heard that the service runs on
    past,       \* every answer there was to give: any may come late
    named,      \* the server was told that the service is deleted
    knows,      \* whether the agent knows of turns
    told,       \* what it was told last, or Nothing: in memory alone
    at,         \* what it is at: "looks", "starting", "stopping", "stopped" (its stop came back) or "fetched"
    asked,      \* the start it asked for, while "starting"
    said,       \* every turn it said that the service runs on: any such word may come late
    written,    \* the turn written beside the data
    here,       \* the image in place, and whether all of it is
    next,       \* the image beside that one, and whether all of it is there, by a mark of its own
    data,       \* "whole" or "gone"
    begun,      \* the backup or restore that was begun last, written beside the data
    boxes,      \* how many containers there are on the data
    on,         \* what the last one was started on
    command,    \* a backup's or a restore's command runs in it
    ending,     \* the runtime was asked to stop it
    left,       \* the starts that agents which are gone asked for, and that are still to come
    done,       \* how many changes of each kind were taken: for the claims
    ran,        \* the highest turn whose image and password a container had: for the claims
    wrong       \* how often something may go wrong yet

control == <<made, lost, rest, deleted, works, inHand, done>>
agent == <<knows, told, at, asked>>
disk == <<written, here, next, data, begun>>
runtime == <<boxes, on, command, ending, left, ran>>
system == <<control, heard, past, named, agent, said, disk, runtime>>
vars == <<system, wrong>>

Turn == Len(made) - 1
Of(t) == made[t + 1]
None == [image |-> 0, whole |-> FALSE]
Whole(image) == [image |-> image, whole |-> TRUE]
First == [image |-> 0, password |-> 0, rest |-> 0, turn |-> 0]
Nothing == [is |-> FALSE, turn |-> 0, gone |-> FALSE, rest |-> 0, work |-> 0]
Now == [is |-> TRUE, turn |-> Turn, gone |-> deleted, rest |-> rest, work |-> IF inHand THEN works ELSE 0]

\* Whether something with this image and password has all that turn t brought, or newer.
Has(what, t) == what.image >= Of(t).image /\ what.password >= Of(t).password

Init ==
    /\ made = <<[image |-> 0, password |-> 0]>> /\ lost = {} /\ rest = 0 /\ deleted = FALSE
    /\ works = 0 /\ inHand = FALSE /\ heard = 0
    /\ past = {[Nothing EXCEPT !.is = TRUE]} /\ named = FALSE
    /\ knows \in BOOLEAN /\ told = Nothing /\ at = "looks" /\ asked = First /\ said = {0}
    /\ written = 0 /\ here = Whole(0) /\ next = None /\ data = "whole" /\ begun = 0
    /\ boxes = 1 /\ on = First /\ command = FALSE /\ ending = FALSE /\ left = {}
    /\ done = [image |-> 0, password |-> 0] /\ ran = 0 /\ wrong = Most

-----------------------------------------------------------------------------
\* The control plane.

\* Somebody read turn t, whenever that was, and changes one thing of it: two at once are two that read the same.
Raises(t, kind) ==
    /\ Turn < MaxTurn /\ ~deleted
    /\ t = Turn \/ Flaw = "unread"
    /\ ~inHand \/ Flaw = "busy"
    /\ made' = Append(made, [Of(t) EXCEPT ![kind] = @ + 1])
    /\ done' = [done EXCEPT ![kind] = @ + 1]
    /\ \/ UNCHANGED lost
       \/ MayBeLost /\ kind = "image" /\ lost' = lost \cup {Of(t).image + 1}
    /\ UNCHANGED <<rest, deleted, works, inHand>>

Releases == rest < MaxRest /\ rest' = rest + 1 /\ UNCHANGED <<made, lost, deleted, works, inHand, done>>

\* `ServiceOps` has where the service has to stand for it.
WorkBegins ==
    /\ works < MaxWork /\ ~inHand /\ ~deleted
    /\ works' = works + 1 /\ inHand' = TRUE
    /\ UNCHANGED <<made, lost, rest, deleted, done>>

\* By the server's word or by its own end.
WorkEnds == inHand /\ inHand' = FALSE /\ UNCHANGED <<made, lost, rest, deleted, works, done>>

Deletes == ~deleted /\ deleted' = TRUE /\ inHand' = FALSE /\ UNCHANGED <<made, lost, rest, works, done>>

Controls ==
    /\ \/ \E t \in 0..Turn, kind \in {"image", "password"} : Raises(t, kind)
       \/ Releases \/ WorkBegins \/ WorkEnds \/ Deletes
    /\ past' = past \cup {Now'}
    /\ UNCHANGED <<heard, named, agent, said, disk, runtime>>

\* A word that comes after a later one changes nothing.
Hears ==
    /\ \E turn \in said : heard' = IF Flaw = "unnamed" THEN Turn ELSE turn
    /\ heard' > heard \/ Flaw = "late"
    /\ UNCHANGED <<control, past, named, agent, said, disk, runtime>>

-----------------------------------------------------------------------------
\* The agent. Told nothing, it leaves everything as it is.

Hands(answer) ==
    /\ told' = answer /\ named' = (named \/ answer.gone)
    /\ UNCHANGED <<control, heard, past, knows, at, asked, said, disk, runtime>>

Receives == told # Now /\ Hands(Now)

\* None from before a delete comes after one that named it: taken as given, as in `ServiceRuns`.
ReceivesAnOldOne == \E answer \in past : (named => answer.gone) /\ answer # told /\ Hands(answer)

IsToRun == told.is /\ ~told.gone
IsNew == told.turn > written
IsHere == here = Whole(Of(told.turn).image)

\* The place has no whole image, and the one beside it is: also under a container, after an agent from before the turn.
IsBeside == ~here.whole /\ next.whole

CanBeHad == Of(told.turn).image \notin lost

\* Beside the image in use, which runs on meanwhile. With none in place, one that is whole beside it is put there first.
Fetches ==
    /\ knows /\ IsToRun /\ IsNew /\ ~IsHere /\ ~IsBeside
    /\ \/ next.image # Of(told.turn).image /\ next' = [None EXCEPT !.image = Of(told.turn).image]
       \/ next.image = Of(told.turn).image /\ ~next.whole /\ CanBeHad /\ next' = Whole(next.image)
    /\ UNCHANGED <<control, heard, past, named, agent, said, written, here, data, begun, runtime>>

IsOnTheDisk == IsHere \/ next = Whole(Of(told.turn).image) \/ (Flaw = "whose" /\ next.whole)

\* With no container there it stops nothing, or a start that an earlier agent left. One that runs is left to a backup or
\* a restore that the agent was told of or that runs in it.
TakesTheTurn ==
    /\ \/ IsNew
       \/ Flaw = "differs" /\ told.rest # on.rest
    /\ IsOnTheDisk \/ IsBeside \/ Flaw = "first"
    /\ boxes = 0 \/ (told.work = 0 /\ ~command)

AsksToStop ==
    /\ at = "looks"
    /\ \/ knows /\ IsToRun /\ TakesTheTurn
       \/ told.gone /\ data = "whole"
    /\ IF Flaw = "looked" /\ boxes = 0 /\ ~told.gone
       THEN at' = "stopped" /\ UNCHANGED ending
       ELSE at' = "stopping" /\ ending' = TRUE
    /\ UNCHANGED <<control, heard, past, named, knows, told, asked, said, disk, boxes, on, command, left, ran>>

\* The old one goes, then the new one takes its place in one step, with the mark that it is whole.
PutsAside ==
    /\ here.whole
    /\ \/ knows /\ at = "stopped" /\ IsToRun /\ IsNew /\ ~IsHere /\ IsOnTheDisk
       \/ ~knows /\ at = "fetched" /\ left = {}
    /\ here' = [here EXCEPT !.whole = FALSE]
    /\ UNCHANGED <<control, heard, past, named, agent, said, written, next, data, begun, runtime>>

PutsInPlace ==
    /\ ~here.whole
    /\ \/ knows /\ at = "stopped" /\ IsToRun /\ UNCHANGED at
       \/ ~knows /\ at = "fetched" /\ at' = "looks"
    /\ here' = [next EXCEPT !.whole = @ \/ ~knows] /\ next' = None
    /\ UNCHANGED <<control, heard, past, named, knows, told, asked, said, written, data, begun, runtime>>

WritesTheTurn ==
    /\ knows /\ at = "stopped" /\ IsToRun /\ IsNew /\ IsHere
    /\ written' = told.turn
    /\ UNCHANGED <<control, heard, past, named, agent, said, here, next, data, begun, runtime>>

\* Where the newer image cannot be had, one that ended is started on the image that is there, and what is written stays.
\* An answer older than what is written starts nothing: its password is an old one, and nothing would tell.
AsksToStart ==
    /\ at \in {"looks", "stopped"} /\ IsToRun /\ boxes = 0 /\ here.whole
    /\ IF knows THEN told.turn = written \/ (IsNew /\ ~IsOnTheDisk /\ Flaw # "waits") ELSE IsHere
    /\ asked' = [image |-> here.image, rest |-> told.rest,
                 password |-> Of(IF Flaw = "kept" THEN written ELSE told.turn).password,
                 turn |-> IF knows /\ IsHere THEN told.turn ELSE on.turn]
    /\ at' = "starting"
    /\ UNCHANGED <<control, heard, past, named, knows, told, said, disk, runtime>>

\* What it does after a stop is judged on what it was told last. When that leaves nothing to do, it looks again.
LooksAgain ==
    /\ at = "stopped"
    /\ ~ENABLED PutsAside /\ ~ENABLED PutsInPlace /\ ~ENABLED WritesTheTurn /\ ~ENABLED AsksToStart
    /\ ~(told.gone /\ data = "whole")
    /\ at' = "looks"
    /\ UNCHANGED <<control, heard, past, named, knows, told, asked, said, disk, runtime>>

Says ==
    /\ knows /\ at = "looks" /\ IsToRun /\ boxes = 1 /\ written \notin said
    /\ said' = said \cup {written}
    /\ UNCHANGED <<control, heard, past, named, agent, disk, runtime>>

BeginsTheCommand ==
    /\ at = "looks" /\ IsToRun /\ boxes = 1 /\ ~command /\ told.work > begun
    /\ begun' = told.work /\ command' = TRUE
    /\ UNCHANGED <<control, heard, past, named, agent, said, written, here, next, data, boxes, on, ending, left, ran>>

\* By itself, or stopped: by its end, as no longer asked for, or as one that an earlier agent left.
CommandEnds ==
    /\ command /\ command' = FALSE
    /\ UNCHANGED <<control, heard, past, named, agent, said, disk, boxes, on, ending, left, ran>>

Removes ==
    /\ at = "stopped" /\ told.gone
    /\ data' = "gone" /\ at' = "looks"
    /\ UNCHANGED <<control, heard, past, named, knows, told, asked, said, written, here, next, begun, runtime>>

\* One from before the turn goes by the image alone. It looks once, fetches, and puts what it fetched in place with no
\* second look. That it is whole it knows in memory alone.
FetchesAsBefore ==
    /\ ~knows /\ at = "looks" /\ IsToRun /\ boxes = 0 /\ ~IsHere /\ CanBeHad
    /\ next' = [None EXCEPT !.image = Of(told.turn).image] /\ at' = "fetched"
    /\ UNCHANGED <<control, heard, past, named, knows, told, asked, said, written, here, data, begun, runtime>>

-----------------------------------------------------------------------------
\* The runtime takes one call at a time for each service, and it outlives the agent. A start changes nothing where the same
\* runs or there is no data; what runs on something else it ends first. A stop waits for every start asked for before it.

Starting == {spec \in {asked} : at = "starting"} \cup left

Answered(spec) ==
    \/ at = "starting" /\ asked = spec /\ at' = "looks" /\ UNCHANGED left
    \/ spec \in left /\ left' = left \ {spec} /\ UNCHANGED at

Highest(spec) == CHOOSE t \in 0..Turn : Has(spec, t) /\ \A more \in (t + 1)..Turn : ~Has(spec, more)

Starts(spec) ==
    /\ Answered(spec)
    /\ IF data = "gone" \/ (boxes > 0 /\ on = spec)
       THEN UNCHANGED <<boxes, on, command, ran>>
       ELSE /\ boxes' = IF boxes = 0 THEN boxes + 1 ELSE boxes
            /\ on' = spec /\ command' = FALSE
            /\ ran' = IF Highest(spec) > ran THEN Highest(spec) ELSE ran
    /\ UNCHANGED <<control, heard, past, named, knows, told, asked, said, disk, ending>>

Stopped ==
    /\ ending /\ left = {}
    /\ ending' = FALSE /\ boxes' = 0 /\ command' = FALSE
    /\ at' = IF at = "stopping" THEN "stopped" ELSE at
    /\ UNCHANGED <<control, heard, past, named, knows, told, asked, said, disk, on, left, ran>>

-----------------------------------------------------------------------------
\* What goes wrong.

Another(knowing) ==
    /\ knows' = knowing /\ told' = Nothing /\ at' = "looks"
    /\ left' = Starting
    /\ written' = CASE Flaw = "memory" -> 0 [] Flaw = "trusts" /\ boxes > 0 -> Turn [] OTHER -> written
    /\ UNCHANGED <<control, heard, past, named, asked, said, here, next, data, begun, boxes, on, command, ending, ran>>

Dies ==
    /\ boxes > 0 /\ boxes' = 0 /\ command' = FALSE
    /\ UNCHANGED <<control, heard, past, named, agent, said, disk, on, ending, left, ran>>

GoesWrong == Another(knows) \/ Dies \/ ReceivesAnOldOne

\* From here on nothing does.
Calms == wrong > 0 /\ wrong' = 0 /\ UNCHANGED system

-----------------------------------------------------------------------------
\* What the agent does, one step after another. Each is enabled until it is done.
Tends ==
    \/ Fetches \/ AsksToStop \/ PutsAside \/ PutsInPlace \/ WritesTheTurn \/ AsksToStart \/ LooksAgain
    \/ Says \/ BeginsTheCommand \/ Removes \/ FetchesAsBefore
Obeys == Stopped \/ \E spec \in Starting : Starts(spec)

GoesOn ==
    \/ Controls \/ Hears \/ Receives \/ Tends \/ CommandEnds \/ Obeys
    \/ ~knows /\ Another(TRUE)

Next ==
    \/ GoesOn /\ UNCHANGED wrong
    \/ wrong > 0 /\ GoesWrong /\ wrong' = wrong - 1
    \/ Calms

Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_system(WorkEnds /\ past' = past \cup {Now'} /\ UNCHANGED <<heard, named, agent, said, disk, runtime>>)
    /\ WF_system(Hears) /\ WF_system(Receives) /\ WF_system(Tends) /\ WF_system(CommandEnds) /\ WF_system(Obeys)

-----------------------------------------------------------------------------
Images == [image : 0..MaxTurn, whole : BOOLEAN]
Specs == [image : 0..MaxTurn, password : 0..MaxTurn, rest : 0..MaxRest, turn : 0..MaxTurn]

TypeOK ==
    /\ Turn \in 0..MaxTurn /\ rest \in 0..MaxRest /\ works \in 0..MaxWork /\ heard \in 0..MaxTurn
    /\ deleted \in BOOLEAN /\ inHand \in BOOLEAN /\ named \in BOOLEAN /\ knows \in BOOLEAN
    /\ told \in past \cup {Nothing} /\ at \in {"looks", "starting", "stopping", "stopped", "fetched"}
    /\ asked \in Specs /\ on \in Specs /\ left \subseteq Specs /\ said \subseteq 0..MaxTurn /\ written \in 0..MaxTurn
    /\ here \in Images /\ next \in Images /\ data \in {"whole", "gone"} /\ begun \in 0..MaxWork
    /\ boxes \in Nat /\ command \in BOOLEAN /\ ending \in BOOLEAN /\ ran \in 0..MaxTurn /\ wrong \in 0..Most
    /\ lost \subseteq 1..MaxTurn

OneOnTheData == boxes <= 1
KeepsItsData == data = "gone" => deleted
NoChangeIsLost == Of(Turn) = done
SaidToRunOnWhatItRan == \A turn \in said \cup {heard} : turn <= ran

RaisedAlone == [][made' # made => (~deleted /\ ~inHand)]_vars

Begins == boxes' > boxes \/ on' # on
StartsOnAWholeImage == [][Begins => (here.whole /\ on'.image = here.image)]_vars
NeverOnAnOlderImage == [][Begins => on'.image >= Of(on.turn).image]_vars
AsksForAStart == at' = "starting" /\ at # "starting"
DeletedIsNotStarted == [][AsksForAStart => ~named]_vars
StartsOnWhatItWasTold ==
    [][AsksForAStart => /\ asked'.password = Of(told.turn).password /\ asked'.rest = told.rest
                        /\ (knows /\ here = Whole(Of(told.turn).image)) => asked'.turn = told.turn]_vars

Stops == at = "looks" /\ at' \in {"stopping", "stopped"} /\ ~told.gone
\* The image of the turn it was told of and no other, but for the one state that `IsBeside` is for. Spelled out: a claim that
\* went by the agent's own `IsOnTheDisk` would hold whatever that says.
StopsWithTheImageHere ==
    [][Stops => (Whole(Of(told.turn).image) \in {here, next} \/ (~here.whole /\ next.whole))]_vars
WrittenNeverFalls == [][written' >= written]_vars
StopsOnlyForTheTurn == [][(Stops /\ boxes > 0) => told.turn > on.turn]_vars
CutsNoWorkShort == [][(Stops /\ boxes > 0) => (told.work = 0 /\ ~command)]_vars

\* An agent that knows of turns has a whole image on the disk at every moment, and exchanges none that runs.
KeepsAnImage == [][(knows /\ (here.whole \/ next.whole)) => (here.whole \/ next.whole)']_vars
ExchangesNoneThatRuns == [][(knows /\ here' # here) => boxes = 0]_vars
SaysWhatRuns == [][said' # said => (boxes = 1 /\ \A turn \in said' \ said : Has(on, turn))]_vars
HeardNeverFalls == [][heard' >= heard]_vars

IsOnTheNewest == boxes = 1 /\ Has(on, Turn) /\ written = Turn /\ heard = Turn
RunsOnTheNewest == <>[](wrong > 0 \/ ~knows \/ deleted \/ Of(Turn).image \in lost \/ IsOnTheNewest)
\* Only an agent from before the turn leaves no whole image (`KeepsAnImage`). There is nothing to start then.
RunsAgain == <>[](wrong > 0 \/ ~knows \/ deleted \/ ~(here.whole \/ next.whole) \/ boxes = 1)
DeletedIsGone == <>[](wrong > 0 \/ ~deleted \/ (boxes = 0 /\ data = "gone"))
=============================================================================
