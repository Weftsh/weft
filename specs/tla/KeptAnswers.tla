---------------------------- MODULE KeptAnswers ----------------------------
(***************************************************************************)
(* The answers a browser keeps between visits to the dashboard, and when   *)
(* they go (epic #398; web/dashboard/src/use-operation.ts).                *)
(*                                                                         *)
(* The tabs of one browser share a session's cookie, which no script can   *)
(* read, a mark of that sign-in, which scripts can, and one place where    *)
(* answers are kept. A tab reads the mark, asks the control plane, and     *)
(* keeps and shows what it answers; another page draws what is kept before *)
(* it has asked anything. Meanwhile people sign out and in, in any tab, a  *)
(* session ends elsewhere, its member is moved to another team or left on  *)
(* none, and a tab closes with a question on its way or an answer half     *)
(* kept. A page has several answers: one is followed on the screen and     *)
(* where it is kept, and any other only says which team it was made for.   *)
(*                                                                         *)
(* Mode "correct": an answer is kept under the mark its question was asked *)
(* under, with its team and its question's place in the order of asking,   *)
(* if the mark is still that one when it comes. Finding what is kept older *)
(* and writing over it is one step. Whatever tab reads the mark removes    *)
(* what is kept under another. Each answer names its team, or says that    *)
(* there is none. A tab told another team takes down what it shows; the    *)
(* newest word on the team is kept beside the answers, and an answer of    *)
(* another team goes, or if its question is the older one, is not kept.    *)
(* "login": kept by who signed in, not by sign-in. "unlooked": kept under  *)
(* the mark the tab read last, not looking whether its question was asked  *)
(* under that one. "signer": only the tab that signs out removes anything. *)
(* "unlocked": a tab looks at what is kept, and writes in a step after it. *)
(* "guessed": only some answers name their team (auth.whoami, today); a    *)
(* tab takes the others to be of the team it heard last. "mended": an      *)
(* answer to a browser with a wrong mark, or none, also sets the right one.*)
(* "left": what shows stays until its own next answer. "stays": that there *)
(* is no team is taken for an error, and what is kept stays. "forgotten":  *)
(* another team's answers are removed, and the word that did it not kept.  *)
(* "markless": an answer to a browser without a mark is not shown either.  *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS
    Tabs,
    People,
    Teams,
    SignIns,    \* how many sign-ins this browser sees
    Questions,  \* how many questions its tabs ask, numbered in the order they are asked
    Moves,      \* how often a member is moved to another team, or to none
    Mode

VARIABLES
    who,        \* who[s]: who signed in at sign-in s; as many as there were
    live,       \* the sign-ins whose session the control plane still knows
    teamOf,     \* teamOf[p]: the team p is on now, or "none"
    moves,
    cookie,     \* the browser's session: a sign-in, or 0
    mark,       \* the mark scripts can read: a sign-in, or 0
    kept,       \* the answer kept
    said,       \* the newest word on the team, kept beside it: in the shape of an answer, its team perhaps "none"
    asked,      \* how many questions were asked
    question,   \* question[q]: where question q is
    tab,        \* tab[t]: whether it is open, and the mark it read last
    told,       \* told[t]: the team, or "none", of the newest question's answer t had since it began
    screen,     \* screen[t]: the team whose answer t shows, or "none"
    over,       \* the sign-ins signed out of, replaced, or said by the control plane to be over
    stray,      \* some tab drew what was kept from another sign-in than the browser's
    heard       \* the newest word on the team of the browser's sign-in a tab was done with, whatever it made of it

vars == <<who, live, teamOf, moves, cookie, mark, kept, said, asked, question, tab, told, screen, over, stray, heard>>

\* `by` and `team` are the truth: the session that asked and its team then. `under` and `named` are what the tab wrote.
Nothing == [by |-> 0, team |-> "none", under |-> 0, named |-> "none", at |-> 0]
Untold == [team |-> "none", at |-> 0]
\* `shows`: its answer is the one followed here, not another; settled when it comes, as nothing hangs on it before.
\* `names`: its answer says its team. `mends`: its answer sets the mark, in mode "mended".
Gone == [at |-> "gone", tab |-> "none", under |-> 0, by |-> 0, team |-> "none", shows |-> FALSE, names |-> FALSE,
         mends |-> FALSE]

Init ==
    /\ who = <<CHOOSE p \in People : TRUE>>      \* whichever: the names say nothing
    /\ live = {1}
    /\ teamOf = [p \in People |-> CHOOSE team \in Teams : TRUE]
    /\ moves = 0
    /\ cookie = 1
    /\ mark \in {0, 1}      \* none: signed in before there were marks
    /\ kept = Nothing
    /\ said = Nothing
    /\ asked = 0
    /\ question = [q \in 1..Questions |-> Gone]
    /\ tab = [t \in Tabs |-> [open |-> FALSE, mark |-> 0]]
    /\ told = [t \in Tabs |-> Untold]
    /\ screen = [t \in Tabs |-> "none"]
    /\ over = {}
    /\ stray = FALSE
    /\ heard = Untold

\* Whether what is kept under sign-in a is taken for sign-in b's own.
Same(a, b) == a # 0 /\ b # 0 /\ (a = b \/ (Mode = "login" /\ who[a] = who[b]))

\* What is left of the answer kept, or of the word beside it, once a tab has read the mark.
Swept(it) == IF Mode # "signer" /\ it.at # 0 /\ ~Same(it.under, mark) THEN Nothing ELSE it

\* The questions once t's page is gone: nobody waits for their answers.
Without(t) == [q \in 1..Questions |-> IF question[q].tab = t THEN Gone ELSE question[q]]

BeginsAfresh(t, open) ==
    /\ told' = [told EXCEPT ![t] = Untold]
    /\ screen' = [screen EXCEPT ![t] = "none"]
    /\ tab' = [tab EXCEPT ![t] = [open |-> open, mark |-> IF open THEN mark ELSE 0]]

-----------------------------------------------------------------------------
\* A page of the dashboard opens in t, or is loaded again: first of all it reads the mark.
Load(t) ==
    /\ BeginsAfresh(t, TRUE)
    /\ kept' = Swept(kept)
    /\ said' = Swept(said)
    /\ question' = Without(t)
    /\ UNCHANGED <<who, live, teamOf, moves, cookie, mark, asked, over, stray, heard>>

\* At any moment, with whatever is on its way left on its way.
Close(t) ==
    /\ tab[t].open
    /\ BeginsAfresh(t, FALSE)
    /\ question' = Without(t)
    /\ UNCHANGED <<who, live, teamOf, moves, cookie, mark, kept, said, asked, over, stray, heard>>

\* An open page finds another mark than it began with: it begins afresh. Its questions are still on their way.
ReadMark(t) ==
    /\ tab[t].open
    /\ tab[t].mark # mark
    /\ BeginsAfresh(t, TRUE)
    /\ kept' = Swept(kept)
    /\ said' = Swept(said)
    /\ UNCHANGED <<who, live, teamOf, moves, cookie, mark, asked, question, over, stray, heard>>

\* A page draws what is kept, before any answer: it looks at the mark and at what is kept in one go.
Draw(t) ==
    /\ tab[t].open
    /\ tab[t].mark = mark
    /\ kept.at # 0
    /\ Same(kept.under, mark)
    /\ told[t].at = 0 \/ told[t].team = kept.named
    /\ screen' = [screen EXCEPT ![t] = kept.team]
    /\ stray' = (stray \/ kept.by # cookie)
    /\ UNCHANGED <<who, live, teamOf, moves, cookie, mark, kept, said, asked, question, tab, told, over, heard>>

\* The question goes with the cookie the browser has now, which may be newer than the mark the tab read.
Ask(t) ==
    /\ tab[t].open
    /\ asked < Questions
    /\ asked' = asked + 1
    /\ \E names \in (IF Mode = "guessed" THEN BOOLEAN ELSE {TRUE}) :
        question' = [question EXCEPT ![asked + 1] =
            [at |-> "asked", tab |-> t, under |-> tab[t].mark, by |-> cookie, team |-> "none", shows |-> FALSE,
             names |-> names, mends |-> Mode = "mended" /\ mark # cookie]]
    /\ UNCHANGED <<who, live, teamOf, moves, cookie, mark, kept, said, tab, told, screen, over, stray, heard>>

\* The control plane answers for the session's team as it is now, or says that the session is on no team (403), or
\* that there is no such session (401).
Answer(q) ==
    /\ question[q].at = "asked"
    /\ question' = [question EXCEPT ![q] =
            IF question[q].by \in live
            THEN LET team == teamOf[who[question[q].by]]
                 IN  [@ EXCEPT !.at = "answered", !.team = team, !.names = @ \/ team = "none"]
            ELSE [@ EXCEPT !.at = "refused"]]
    /\ UNCHANGED <<who, live, teamOf, moves, cookie, mark, kept, said, asked, tab, told, screen, over, stray, heard>>

\* "The session is over" clears the mark, whichever the browser has by now: the browser does that, not the page.
Refused(q) ==
    /\ question[q].at = "refused"
    /\ mark' = 0
    /\ over' = over \cup ({question[q].by} \ {0})
    /\ question' = [question EXCEPT ![q] = Gone]
    /\ UNCHANGED <<who, live, teamOf, moves, cookie, kept, said, asked, tab, told, screen, stray, heard>>

\* An answer comes. The tab looks at the mark again: one asked under another is dropped, and so is one of another
\* team than a newer question's answer named. What is left is shown, and kept in the next step: without a mark then and
\* now, only shown. Told another team, or none, the tab takes down what it shows of the one before, whichever of its
\* answers said so.
Arrive(q, shows) ==
    LET it == question[q]
        t == it.tab
        now == IF it.mends THEN it.by ELSE mark
        ours == Mode = "unlooked" \/ (it.under = now /\ (Mode = "markless" => now # 0))
        newest == q > told[t].at
        team == IF it.names THEN it.team ELSE told[t].team      \* the team the tab takes it to be of
        fits == ours /\ (newest \/ team = told[t].team)
        under == IF Mode = "unlooked" THEN tab[t].mark ELSE it.under
        writes == fits /\ under # 0 /\ (it.names \/ team # "none")
                       /\ (Mode = "unlocked" /\ shows => q > kept.at)
    IN  /\ it.at = "answered"
        /\ mark' = now
        /\ told' = IF ours /\ newest /\ it.names THEN [told EXCEPT ![t] = [team |-> it.team, at |-> q]] ELSE told
        /\ screen' = IF fits /\ shows THEN [screen EXCEPT ![t] = it.team]
                     ELSE IF Mode # "left" /\ told'[t].at # 0 /\ screen[t] # told'[t].team
                          THEN [screen EXCEPT ![t] = "none"]
                          ELSE screen
        /\ question' = [question EXCEPT ![q] =
                IF writes THEN [Gone EXCEPT !.at = "writing", !.tab = t, !.under = under, !.by = it.by,
                                            !.team = it.team, !.shows = shows]
                          ELSE Gone]
        /\ UNCHANGED <<who, live, teamOf, moves, cookie, kept, said, asked, tab, over, stray, heard>>

\* Under a lock all tabs take. The answer's word on the team is kept if it is the newest, and what is kept of another
\* team goes. An older word gives way: its answer is kept only if it is of the team said since. An answer to a question
\* asked before the one kept is not written over it. Anything may have happened since the tab looked at the mark, which
\* no lock holds still.
Write(q) ==
    LET it == question[q]
        word == [by |-> it.by, team |-> it.team, under |-> it.under, named |-> it.team, at |-> q]
        deaf == Mode = "stays" /\ it.team = "none"
        newest == q > said.at
        left == IF newest /\ kept.at # 0 /\ kept.named # it.team THEN Nothing ELSE kept
    IN  /\ it.at = "writing"
        /\ said' = IF newest /\ ~deaf /\ Mode # "forgotten" THEN word ELSE said
        /\ kept' = IF deaf \/ (~newest /\ said.named # it.team) THEN kept
                   ELSE IF it.shows /\ it.team # "none" /\ (Mode = "unlocked" \/ q > left.at) THEN word
                   ELSE left
        /\ heard' = IF it.by = cookie /\ q > heard.at THEN [team |-> it.team, at |-> q] ELSE heard
        /\ question' = [question EXCEPT ![q] = Gone]
        /\ UNCHANGED <<who, live, teamOf, moves, cookie, mark, asked, tab, told, screen, over, stray>>

\* The tab that signs out goes to a new page, which has yet to load.
SignOut(t) ==
    /\ tab[t].open
    /\ cookie # 0
    /\ live' = live \ {cookie}
    /\ over' = over \cup {cookie}
    /\ cookie' = 0
    /\ mark' = 0
    /\ kept' = IF Mode = "signer" THEN Nothing ELSE kept
    /\ said' = IF Mode = "signer" THEN Nothing ELSE said
    /\ BeginsAfresh(t, FALSE)
    /\ question' = Without(t)
    /\ heard' = Untold
    /\ UNCHANGED <<who, teamOf, moves, asked, stray>>

\* The session ends where this browser does not see it: its time is up, or somebody ended it.
EndElsewhere ==
    /\ cookie \in live
    /\ live' = live \ {cookie}
    /\ UNCHANGED <<who, teamOf, moves, cookie, mark, kept, said, asked, question, tab, told, screen, over, stray,
                   heard>>

\* Somebody signs in, the same person or another, also over a session that is there: that one ends.
SignIn(p) ==
    /\ Len(who) < SignIns
    /\ who' = Append(who, p)
    /\ live' = (live \ {cookie}) \cup {Len(who) + 1}
    /\ over' = over \cup ({cookie} \ {0})
    /\ cookie' = Len(who) + 1
    /\ mark' = Len(who) + 1
    /\ heard' = Untold
    /\ UNCHANGED <<teamOf, moves, kept, said, asked, question, tab, told, screen, stray>>

\* To another team, or off the only one: the session stays, and so does its mark.
Move(p) ==
    /\ moves < Moves
    /\ moves' = moves + 1
    /\ \E team \in (Teams \cup {"none"}) \ {teamOf[p]} : teamOf' = [teamOf EXCEPT ![p] = team]
    /\ UNCHANGED <<who, live, cookie, mark, kept, said, asked, question, tab, told, screen, over, stray, heard>>

Next ==
    \/ \E t \in Tabs : Load(t) \/ Close(t) \/ ReadMark(t) \/ Draw(t) \/ Ask(t) \/ SignOut(t)
    \/ \E q \in 1..Questions : Answer(q) \/ Refused(q) \/ Write(q) \/ \E shows \in BOOLEAN : Arrive(q, shows)
    \/ EndElsewhere
    \/ \E p \in People : SignIn(p) \/ Move(p)

\* All that is asked of the people: some page of the dashboard is opened again in the end.
Spec == Init /\ [][Next]_vars /\ WF_vars(\E t \in Tabs : Load(t))

-----------------------------------------------------------------------------
TypeOK ==
    /\ live \subseteq 1..Len(who)
    /\ over \subseteq 1..Len(who)
    /\ cookie \in 0..Len(who)
    /\ mark \in 0..Len(who)
    /\ asked \in 0..Questions
    /\ kept.at \in 0..asked
    /\ said.at \in 0..asked
    /\ \A q \in 1..Questions : question[q].at \in {"gone", "asked", "answered", "refused", "writing"}
    /\ \A t \in Tabs : screen[t] \in Teams \cup {"none"} /\ told[t].at \in 0..asked

(* No tab draws an answer that was kept under another sign-in than the one the browser has. *)
OnlyThisSignIns == ~stray

(* Once the control plane has told a tab which team its session acts for, or that there is none, the tab shows no  *)
(* answer of another.                                                                                            *)
OnlyTheTeamTold == \A t \in Tabs : told[t].at # 0 /\ screen[t] # "none" => screen[t] = told[t].team

(* Once a tab is done with an answer that names the team of the browser's sign-in, or says there is none, nothing *)
(* asked for before it is kept of another team, whatever comes late. What is kept under a mark that is gone is   *)
(* never drawn, and GoneInTheEnd says that it goes.                                                              *)
OnlyTheTeamSaid ==
    kept.at # 0 /\ kept.by = mark /\ heard.at > kept.at => kept.team = heard.team

(* An answer is shown when it comes under the mark its question was asked under, or under none if there was none, and *)
(* no newer one has named the team. The claims above say only what is never shown: showing nothing would keep them.  *)
NothingHeldBack ==
    [][\A q \in 1..Questions :
        LET it == question[q]
        IN  Arrive(q, TRUE) /\ it.under = mark /\ q > told[it.tab].at => screen'[it.tab] = it.team]_vars

(* An older answer never takes the place of a newer one that is kept. *)
NeverOlder == [][kept.at # 0 /\ kept'.at # 0 => kept'.at >= kept.at]_vars

(* Once a sign-in is over, what was kept from it goes, and stays gone: answers, and the word on its team. *)
GoneInTheEnd == \A s \in 1..SignIns : (s \in over) ~> [](kept.by # s /\ said.by # s)
=============================================================================
