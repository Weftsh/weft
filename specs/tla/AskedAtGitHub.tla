--------------------------- MODULE AskedAtGitHub ---------------------------
(***************************************************************************)
(* What a person's yes at GitHub is worth: one request, once.              *)
(*                                                                         *)
(* A browser's session alone gives nothing that acts on its own: signing   *)
(* the command line in, full access for an MCP client and adding a member  *)
(* are each confirmed at GitHub. A signed-in person presses the button. The*)
(* control plane seals what was asked, with who asked, for which team,     *)
(* until when and a nonce, and the browser keeps that while it is at       *)
(* GitHub. GitHub names whoever is signed in there and sends the browser   *)
(* back. The control plane opens what was sealed, compares, takes the      *)
(* nonce, and does what was asked if the team and the time still stand.    *)
(*                                                                         *)
(* A session says who somebody was when it was made. Who sits at the       *)
(* browser now, only GitHub is asked, and it may name another person than  *)
(* the session does. Each request comes back "straight", as GitHub sends   *)
(* the browser, and may come back "again", at the same moment or later:    *)
(* that one brings whatever the browser likes, such as GitHub's answer to  *)
(* another request, or to the sign-in the session came from.               *)
(*                                                                         *)
(* Variant "session" asks GitHub nothing. "anyone" does not compare whom   *)
(* GitHub named. "looking" looks the nonce up and keeps it a step later.   *)
(* "who" takes a yes for a person's yes, to whatever comes with it.        *)
(* "early" looks at the team and the time before it takes the nonce, and   *)
(* not again. "one" has the browser keep the newest request alone, as the  *)
(* one sign-in cookie does.                                                *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    People,
    Browsers,
    Kinds,      \* what may be asked: the command line, an MCP client, a member
    Teams,
    Last,       \* requests are numbered 1..Last, in the order they are asked
    Asks,       \* Asks[r]: what request r may ask, and from which browser
    Session,    \* Session[b]: whose session browser b holds
    Twice,      \* the requests a browser may come back with again
    MaxCrashes,
    Variant     \* "safe", "session", "anyone", "looking", "who", "early" or "one"

VARIABLES
    member,     \* <<person, team>>: who is on which team now
    asked,      \* asked[r]: what request r asks, and from which browser
    named,      \* named[r]: whom GitHub named in its answer to r
    late,       \* late[r]: r's time ran out
    nonce,      \* nonce[r]: r's nonce is taken
    back,       \* back[<<r, w>>]: the browser coming back with r, and what the control plane did with it
    hit,        \* hit[r]: a crash cut off a return of r
    retry,      \* retry[r]: r asks what a request that a crash had cut off by then asked
    crashes

vars == <<member, asked, named, late, nonce, back, hit, retry, crashes>>

Requests == 1..Last
Ways == {"straight", "again"}
Returns == {x \in Requests \X Ways : x[2] = "straight" \/ x[1] \in Twice}
Of(r) == {x \in Returns : x[1] = r}

NotAsked == [browser |-> "none", kind |-> "none", team |-> "none"]
Nobody == "nobody"

\* GitHub's answers: to request q, to the sign-in a session came from (0), and none at all.
Answer(q, who) == [to |-> q, who |-> who]
SignIn == 0
NoAnswer == Answer(SignIn, Nobody)

What(r) == [kind |-> asked[r].kind, team |-> asked[r].team]
Whats == [kind: Kinds, team: Teams]
NoWhat == [kind |-> "none", team |-> "none"]

Away == [at |-> "away", yes |-> NoAnswer, what |-> NoWhat, stood |-> FALSE]

IsAsked(r) == asked[r] # NotAsked
Asker(r) == Session[asked[r].browser]
OnTeam(r) == IsAsked(r) => <<Asker(r), asked[r].team>> \in member
Stands(r) == ~late[r] /\ OnTeam(r)

TypeOK ==
    /\ member \subseteq People \X Teams
    /\ \A r \in Requests : IsAsked(r) => asked[r] \in [browser: Browsers, kind: Kinds, team: Teams]
    /\ named \in [Requests -> People \cup {Nobody}]
    /\ late \in [Requests -> BOOLEAN]
    /\ nonce \in [Requests -> BOOLEAN]
    /\ \A x \in Returns : back[x].at \in {"away", "opened", "seen", "took", "granted", "refused", "cut"}
    /\ hit \in [Requests -> BOOLEAN]
    /\ retry \in [Requests -> BOOLEAN]
    /\ crashes \in 0..MaxCrashes

Init ==
    /\ member = People \X Teams
    /\ asked = [r \in Requests |-> NotAsked]
    /\ named = [r \in Requests |-> Nobody]
    /\ late = [r \in Requests |-> FALSE]
    /\ nonce = [r \in Requests |-> FALSE]
    /\ back = [x \in Returns |-> Away]
    /\ hit = [r \in Requests |-> FALSE]
    /\ retry = [r \in Requests |-> FALSE]
    /\ crashes = 0

AtWork(x) == back[x].at \in {"opened", "seen", "took"}

Granted(r) == \E x \in Of(r) : back[x].at = "granted"

\* r is over: nothing is at work on it, and it was granted, refused as it came back from GitHub, or its time ran out.
Over(r) ==
    /\ \A x \in Of(r) : ~AtWork(x)
    /\ Granted(r) \/ late[r] \/ back[<<r, "straight">>].at = "refused"

(***************************************************************************)
(* The person, GitHub and time.                                            *)
(***************************************************************************)

\* Whoever sits at a browser presses the button. The control plane seals r, and the browser goes to GitHub.
Ask(r, ask) ==
    /\ ~IsAsked(r)
    /\ \A q \in 1..(r - 1) : IsAsked(q)
    /\ <<Session[ask.browser], ask.team>> \in member
    /\ asked' = [asked EXCEPT ![r] = ask]
    /\ retry' = [retry EXCEPT ![r] = \E q \in Requests : hit[q] /\ asked[q] = ask]
    /\ UNCHANGED <<member, named, late, nonce, back, hit, crashes>>

\* GitHub answers r with p, whoever is signed in there in that browser by now. It may never answer: nobody is signed in
\* there, or they close the page. An answer after r's time ran out is left out: what is late is refused, whatever it
\* brings.
Name(r, p) ==
    /\ IsAsked(r)
    /\ ~late[r]
    /\ named[r] = Nobody
    /\ named' = [named EXCEPT ![r] = p]
    /\ UNCHANGED <<member, asked, late, nonce, back, hit, retry, crashes>>

\* Time runs out for r. Once r is over the clock changes nothing more for it.
RunOut(r) ==
    /\ IsAsked(r)
    /\ ~late[r]
    /\ ~Over(r)
    /\ late' = [late EXCEPT ![r] = TRUE]
    /\ UNCHANGED <<member, asked, named, nonce, back, hit, retry, crashes>>

\* p, who asked something for team t, is off it, at any moment: while at GitHub, or while the control plane is at work
\* on their return.
Leave(p, t) ==
    /\ \E r \in Requests : IsAsked(r) /\ Asker(r) = p /\ asked[r].team = t /\ ~Over(r)
    /\ <<p, t>> \in member
    /\ member' = member \ {<<p, t>>}
    /\ UNCHANGED <<asked, named, late, nonce, back, hit, retry, crashes>>

(***************************************************************************)
(* The browser comes back.                                                 *)
(***************************************************************************)

\* The answers of GitHub that browser b has seen. The oldest is from the sign-in its session came from.
Seen(b) ==
    {Answer(SignIn, Session[b])}
        \cup {Answer(q, named[q]) : q \in {q \in Requests : asked[q].browser = b /\ named[q] # Nobody}}

\* "one": a request asked later from the same browser took r's place in it.
Kept(r) == Variant = "one" => \A q \in Requests : q > r => asked[q].browser # asked[r].browser

\* What the control plane compares. That the answer is to this very request, and not only that some answer names the
\* asker, is the control plane's to hold: the browser brings both, and may pair them as it likes.
Holds(r, yes, what) ==
    /\ Stands(r)
    /\ Kept(r)
    /\ Variant \in {"session", "anyone"} \/ yes.who = Asker(r)
    /\ Variant \in {"session", "who"} \/ yes.to = r
    /\ Variant = "who" \/ what = What(r)

\* Turned away. One that came straight from GitHub is over with that. Any other changed nothing by coming, and may come
\* as often as it likes.
Refuse(x) == back' = [back EXCEPT ![x] = IF x[2] = "straight" THEN [Away EXCEPT !.at = "refused"] ELSE Away]

Open(x, yes, what) ==
    /\ back[x].at = "away"
    /\ IF Holds(x[1], yes, what)
       THEN back' = [back EXCEPT ![x] = [at |-> "opened", yes |-> yes, what |-> what, stood |-> FALSE]]
       ELSE Refuse(x)
    /\ UNCHANGED <<member, asked, named, late, nonce, hit, retry, crashes>>

\* As GitHub sends the browser back: with the answer to r, and what was sealed for r.
Straight(r) ==
    /\ IsAsked(r)
    /\ IF Variant = "session"
       THEN Open(<<r, "straight">>, NoAnswer, What(r))
       ELSE named[r] # Nobody /\ Open(<<r, "straight">>, Answer(r, named[r]), What(r))

\* With r once more, any answer this browser has seen, and any word on what it is for.
Again(r) ==
    /\ r \in Twice
    /\ IsAsked(r)
    /\ \E yes \in Seen(asked[r].browser), what \in Whats : Open(<<r, "again">>, yes, what)

\* Takes the nonce in one atomic insert-if-absent.
Take(x) ==
    /\ Variant # "looking"
    /\ back[x].at = "opened"
    /\ IF nonce[x[1]]
       THEN Refuse(x) /\ UNCHANGED nonce
       ELSE /\ back' = [back EXCEPT ![x].at = "took"]
            /\ nonce' = [nonce EXCEPT ![x[1]] = TRUE]
    /\ UNCHANGED <<member, asked, named, late, hit, retry, crashes>>

\* Looking: sees whether the nonce is free ...
Look(x) ==
    /\ Variant = "looking"
    /\ back[x].at = "opened"
    /\ IF nonce[x[1]] THEN Refuse(x) ELSE back' = [back EXCEPT ![x].at = "seen"]
    /\ UNCHANGED <<member, asked, named, late, nonce, hit, retry, crashes>>

\* ... and keeps it later, whatever happened in between.
Keep(x) ==
    /\ back[x].at = "seen"
    /\ back' = [back EXCEPT ![x].at = "took"]
    /\ nonce' = [nonce EXCEPT ![x[1]] = TRUE]
    /\ UNCHANGED <<member, asked, named, late, hit, retry, crashes>>

\* Does what was asked, if the team and the time still stand at this moment: they were compared before the nonce was
\* taken, and may have changed since.
Do(x) ==
    /\ back[x].at = "took"
    /\ IF Variant = "early" \/ Stands(x[1])
       THEN back' = [back EXCEPT ![x].at = "granted", ![x].stood = Stands(x[1])]
       ELSE Refuse(x)
    /\ UNCHANGED <<member, asked, named, late, nonce, hit, retry, crashes>>

\* The control plane crashes: every return it was at work on is cut off, and a nonce that was taken stays taken.
Crash ==
    /\ crashes < MaxCrashes
    /\ \E x \in Returns : AtWork(x)
    /\ crashes' = crashes + 1
    /\ back' = [x \in Returns |->
                    IF ~AtWork(x) THEN back[x]
                    ELSE IF x[2] = "straight" THEN [Away EXCEPT !.at = "cut"] ELSE Away]
    /\ hit' = [r \in Requests |-> hit[r] \/ \E x \in Of(r) : AtWork(x)]
    /\ UNCHANGED <<member, asked, named, late, nonce, retry>>

-----------------------------------------------------------------------------
\* Nothing is left that has to happen.
Rest ==
    /\ \A r \in Requests : IsAsked(r) => Over(r)
    /\ UNCHANGED vars

Work(x) == Take(x) \/ Look(x) \/ Keep(x) \/ Do(x)

Next ==
    \/ \E r \in Requests :
        \/ \E ask \in Asks[r] : Ask(r, ask)
        \/ \E p \in People : Name(r, p)
        \/ RunOut(r)
        \/ Straight(r)
        \/ Again(r)
    \/ \E p \in People, t \in Teams : Leave(p, t)
    \/ \E x \in Returns : Work(x)
    \/ Crash
    \/ Rest

\* A browser GitHub sends back arrives, and the control plane goes on with what it is at work on. Time runs out for a
\* request that nobody came back with. For one that was answered it may too, but nothing here counts on it: a request
\* turned away without a reason is not excused by the clock.
Fair ==
    /\ \A r \in Requests :
        /\ WF_vars(Straight(r))
        /\ WF_vars(RunOut(r) /\ back[<<r, "straight">>].at \in {"away", "cut"})
    /\ \A x \in Returns : WF_vars(Work(x))

Spec == Init /\ [][Next]_vars /\ Fair

(***************************************************************************)
(* What must never happen.                                                 *)
(***************************************************************************)

Grants == {x \in Returns : back[x].at = "granted"}

\* Nothing is granted unless GitHub named the very person who asked, and after they asked: its answer to the sign-in
\* their session came from is older than any request.
OnlyWhatGitHubConfirmed ==
    \A x \in Grants : back[x].yes.who = Asker(x[1]) /\ back[x].yes.to # SignIn

\* What is granted is the request GitHub was asked about, of its kind and for its team.
GrantedAsAsked ==
    \A x \in Grants : back[x].yes.to = x[1] /\ back[x].what = What(x[1])

\* One yes grants once.
OneYesGrantsOnce ==
    \A x, y \in Grants : x # y => back[x].yes # back[y].yes

\* Nothing is granted after its time ran out, or for a team the person is no longer on.
GrantedWhileItStands ==
    \A x \in Grants : back[x].stood

(***************************************************************************)
(* What must happen in the end.                                            *)
(***************************************************************************)

\* Each reads "again and again, r is no longer waiting". What excuses r (late, off the team, cut off) and what grants it
\* stay so, so that is "in the end", and TLC checks it in a fraction of the time that "leads to" takes.

NamedByGitHub(r) == IsAsked(r) /\ named[r] = Asker(r)

\* Whom GitHub names in time, still on the team, on a control plane that stays up, gets what they asked.
NamedInTimeGetsIt ==
    \A r \in Requests : []<>(NamedByGitHub(r) /\ Stands(r) /\ ~hit[r] => Granted(r))

\* Every request ends: granted, refused or run out.
EveryRequestEnds ==
    \A r \in Requests : []<>(IsAsked(r) => Over(r))

\* After a crash cut a request off, the same asked again is granted: nothing of the first stands in its way.
AskedAgainAfterACrash ==
    \A r \in Requests : []<>(retry[r] /\ NamedByGitHub(r) /\ Stands(r) => Granted(r))
=============================================================================
