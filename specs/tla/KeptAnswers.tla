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
(* session ends elsewhere, its member is moved to another team, and a tab  *)
(* closes with a question on its way or an answer half kept.               *)
(* One answer is kept here: the rules never compare two different ones.    *)
(*                                                                         *)
(* Mode "correct": an answer is kept under the mark its question was asked *)
(* under, with its team and its question's place in the order of asking,   *)
(* if the mark is still that one when it comes. Finding what is kept older *)
(* and writing over it is one step. Whatever tab reads the mark removes    *)
(* what is kept under another. Each answer names its team.                 *)
(* "login": kept by who signed in, not by sign-in. "unlooked": kept under  *)
(* the mark the tab read last, not looking whether its question was asked  *)
(* under that one. "signer": only the tab that signs out removes anything. *)
(* "unlocked": a tab looks at what is kept, and writes in a step after it. *)
(* "guessed": only some answers name their team (auth.whoami, today); a    *)
(* tab takes the others to be of the team it heard last. "mended": an      *)
(* answer to a browser with a wrong mark, or none, also sets the right one.*)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS
    Tabs,
    People,
    Teams,
    SignIns,    \* how many sign-ins this browser sees
    Questions,  \* how many questions its tabs ask, numbered in the order they are asked
    Moves,      \* how often a member is moved to another team
    Mode

VARIABLES
    who,        \* who[s]: who signed in at sign-in s; as many as there were
    live,       \* the sign-ins whose session the control plane still knows
    teamOf,     \* teamOf[p]: the team p is on now
    moves,
    cookie,     \* the browser's session: a sign-in, or 0
    mark,       \* the mark scripts can read: a sign-in, or 0
    kept,       \* the answer kept
    asked,      \* how many questions were asked
    question,   \* question[q]: where question q is
    tab,        \* tab[t]: whether it is open, and the mark it read last
    told,       \* told[t]: the team of the newest question's answer t had since it began, whatever t makes of it
    screen,     \* screen[t]: the team whose answer t shows, or "none"
    over,       \* the sign-ins signed out of, replaced, or said by the control plane to be over
    stray       \* some tab drew what was kept from another sign-in than the browser's

vars == <<who, live, teamOf, moves, cookie, mark, kept, asked, question, tab, told, screen, over, stray>>

\* `by` and `team` are the truth: the session that asked and its team then. `under` and `named` are what the tab wrote.
Nothing == [by |-> 0, team |-> "none", under |-> 0, named |-> "none", at |-> 0]
Untold == [team |-> "none", at |-> 0]
\* `names`: its answer says its team. `mends`: its answer sets the mark, in mode "mended".
Gone == [at |-> "gone", tab |-> "none", under |-> 0, by |-> 0, team |-> "none", names |-> FALSE, mends |-> FALSE]

Init ==
    /\ who = <<CHOOSE p \in People : TRUE>>      \* whichever: the names say nothing
    /\ live = {1}
    /\ teamOf = [p \in People |-> CHOOSE team \in Teams : TRUE]
    /\ moves = 0
    /\ cookie = 1
    /\ mark \in {0, 1}      \* none: signed in before there were marks
    /\ kept = Nothing
    /\ asked = 0
    /\ question = [q \in 1..Questions |-> Gone]
    /\ tab = [t \in Tabs |-> [open |-> FALSE, mark |-> 0]]
    /\ told = [t \in Tabs |-> Untold]
    /\ screen = [t \in Tabs |-> "none"]
    /\ over = {}
    /\ stray = FALSE

\* Whether what is kept under sign-in a is taken for sign-in b's own.
Same(a, b) == a # 0 /\ b # 0 /\ (a = b \/ (Mode = "login" /\ who[a] = who[b]))

\* What is left once a tab has read the mark.
Swept == IF Mode # "signer" /\ kept.at # 0 /\ ~Same(kept.under, mark) THEN Nothing ELSE kept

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
    /\ kept' = Swept
    /\ question' = Without(t)
    /\ UNCHANGED <<who, live, teamOf, moves, cookie, mark, asked, over, stray>>

\* At any moment, with whatever is on its way left on its way.
Close(t) ==
    /\ tab[t].open
    /\ BeginsAfresh(t, FALSE)
    /\ question' = Without(t)
    /\ UNCHANGED <<who, live, teamOf, moves, cookie, mark, kept, asked, over, stray>>

\* An open page finds another mark than it began with: it begins afresh. Its questions are still on their way.
ReadMark(t) ==
    /\ tab[t].open
    /\ tab[t].mark # mark
    /\ BeginsAfresh(t, TRUE)
    /\ kept' = Swept
    /\ UNCHANGED <<who, live, teamOf, moves, cookie, mark, asked, question, over, stray>>

\* A page draws what is kept, before any answer: it looks at the mark and at what is kept in one go.
Draw(t) ==
    /\ tab[t].open
    /\ tab[t].mark = mark
    /\ kept.at # 0
    /\ Same(kept.under, mark)
    /\ told[t].at = 0 \/ told[t].team = kept.named
    /\ screen' = [screen EXCEPT ![t] = kept.team]
    /\ stray' = (stray \/ kept.by # cookie)
    /\ UNCHANGED <<who, live, teamOf, moves, cookie, mark, kept, asked, question, tab, told, over>>

\* The question goes with the cookie the browser has now, which may be newer than the mark the tab read.
Ask(t) ==
    /\ tab[t].open
    /\ asked < Questions
    /\ asked' = asked + 1
    /\ \E names \in (IF Mode = "guessed" THEN BOOLEAN ELSE {TRUE}) :
        question' = [question EXCEPT ![asked + 1] =
            [at |-> "asked", tab |-> t, under |-> tab[t].mark, by |-> cookie, team |-> "none", names |-> names,
             mends |-> Mode = "mended" /\ mark # cookie]]
    /\ UNCHANGED <<who, live, teamOf, moves, cookie, mark, kept, tab, told, screen, over, stray>>

\* The control plane answers for the session's team as it is now, or says that there is no such session.
Answer(q) ==
    /\ question[q].at = "asked"
    /\ question' = [question EXCEPT ![q] =
            IF question[q].by \in live THEN [@ EXCEPT !.at = "answered", !.team = teamOf[who[question[q].by]]]
                                       ELSE [@ EXCEPT !.at = "refused"]]
    /\ UNCHANGED <<who, live, teamOf, moves, cookie, mark, kept, asked, tab, told, screen, over, stray>>

\* "The session is over" clears the mark, whichever the browser has by now: the browser does that, not the page.
Refused(q) ==
    /\ question[q].at = "refused"
    /\ mark' = 0
    /\ over' = over \cup ({question[q].by} \ {0})
    /\ question' = [question EXCEPT ![q] = Gone]
    /\ UNCHANGED <<who, live, teamOf, moves, cookie, kept, asked, tab, told, screen, stray>>

\* An answer comes. The tab looks at the mark again: one asked under another is dropped, and so is one of another
\* team than a newer question's answer named. What is left is shown, and kept in the next step.
Arrive(q) ==
    LET it == question[q]
        t == it.tab
        now == IF it.mends THEN it.by ELSE mark
        ours == Mode = "unlooked" \/ it.under = now
        newest == q > told[t].at
        team == IF it.names THEN it.team ELSE told[t].team      \* the team the tab takes it to be of
        fits == ours /\ (newest \/ team = told[t].team)
        under == IF Mode = "unlooked" THEN tab[t].mark ELSE it.under
        writes == fits /\ under # 0 /\ team # "none" /\ (Mode = "unlocked" => q > kept.at)
    IN  /\ it.at = "answered"
        /\ mark' = now
        /\ told' = IF ours /\ newest /\ it.names THEN [told EXCEPT ![t] = [team |-> it.team, at |-> q]] ELSE told
        /\ screen' = IF fits THEN [screen EXCEPT ![t] = it.team] ELSE screen
        /\ question' = [question EXCEPT ![q] =
                IF writes THEN [Gone EXCEPT !.at = "writing", !.tab = t, !.under = under, !.by = it.by, !.team = it.team]
                          ELSE Gone]
        /\ UNCHANGED <<who, live, teamOf, moves, cookie, kept, asked, tab, over, stray>>

\* Under a lock all tabs take: an answer to a question asked before the one kept is not written over it. Anything may
\* have happened since the tab looked at the mark, which no lock holds still.
Write(q) ==
    /\ question[q].at = "writing"
    /\ kept' = IF Mode = "unlocked" \/ q > kept.at
               THEN [by |-> question[q].by, team |-> question[q].team, under |-> question[q].under,
                     named |-> question[q].team, at |-> q]
               ELSE kept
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
    /\ BeginsAfresh(t, FALSE)
    /\ question' = Without(t)
    /\ UNCHANGED <<who, teamOf, moves, asked, stray>>

\* The session ends where this browser does not see it: its time is up, or somebody ended it.
EndElsewhere ==
    /\ cookie \in live
    /\ live' = live \ {cookie}
    /\ UNCHANGED <<who, teamOf, moves, cookie, mark, kept, asked, question, tab, told, screen, over, stray>>

\* Somebody signs in, the same person or another, also over a session that is there: that one ends.
SignIn(p) ==
    /\ Len(who) < SignIns
    /\ who' = Append(who, p)
    /\ live' = (live \ {cookie}) \cup {Len(who) + 1}
    /\ over' = over \cup ({cookie} \ {0})
    /\ cookie' = Len(who) + 1
    /\ mark' = Len(who) + 1
    /\ UNCHANGED <<teamOf, moves, kept, asked, question, tab, told, screen, stray>>

Move(p) ==
    /\ moves < Moves
    /\ moves' = moves + 1
    /\ \E team \in Teams \ {teamOf[p]} : teamOf' = [teamOf EXCEPT ![p] = team]
    /\ UNCHANGED <<who, live, cookie, mark, kept, asked, question, tab, told, screen, over, stray>>

Next ==
    \/ \E t \in Tabs : Load(t) \/ Close(t) \/ ReadMark(t) \/ Draw(t) \/ Ask(t) \/ SignOut(t)
    \/ \E q \in 1..Questions : Answer(q) \/ Refused(q) \/ Arrive(q) \/ Write(q)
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
    /\ \A q \in 1..Questions : question[q].at \in {"gone", "asked", "answered", "refused", "writing"}
    /\ \A t \in Tabs : screen[t] \in Teams \cup {"none"} /\ told[t].at \in 0..asked

(* No tab draws an answer that was kept under another sign-in than the one the browser has. *)
OnlyThisSignIns == ~stray

(* Once the control plane has told a tab which team its session acts for, the tab shows no answer of another. *)
OnlyTheTeamTold == \A t \in Tabs : told[t].at # 0 /\ screen[t] # "none" => screen[t] = told[t].team

(* An older answer never takes the place of a newer one that is kept. *)
NeverOlder == [][kept.at # 0 /\ kept'.at # 0 => kept'.at >= kept.at]_vars

(* Once a sign-in is over, what was kept from it goes, and stays gone. *)
GoneInTheEnd == \A s \in 1..SignIns : (s \in over) ~> [](kept.by # s)
=============================================================================
