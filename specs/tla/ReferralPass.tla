---------------------------- MODULE ReferralPass ----------------------------
(***************************************************************************)
(* Whom the pass over the waiting referrals asks Stripe about next         *)
(* (decision 0198). What one try does with the credit is ReferralReward.   *)
(*                                                                         *)
(* Several control planes run a pass at once, and each may stop and start  *)
(* again at any time, as often as it likes. A pass takes a few referrals,  *)
(* and asks about them one after another. A friend may pay at any time,    *)
(* also long after their referral was asked about, and Stripe's event of   *)
(* it may never arrive.                                                    *)
(*                                                                         *)
(* When a referral was last taken is written on it. Those never taken go   *)
(* first, the oldest made first, then the one taken longest ago, and none  *)
(* until a day after it was taken.                                         *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    Planes,
    Referrals,      \* 1..N, in the order they are made
    Limit,          \* the most a pass takes
    OnReferral,     \* FALSE: each control plane keeps in memory where it stands among them, the oldest first
    OneStep,        \* FALSE: a pass reads whom to take, and marks them after
    LongestFirst    \* FALSE: the oldest made goes first, whenever it was taken

VARIABLES
    made,       \* how many referrals there are
    paid,       \* those whose team has paid
    credited,
    taken,      \* those taken at least once, the one taken longest ago first
    rests,      \* those marked as taken within a day
    today,      \* history: how often each was taken since a day began for it
    read,       \* what each pass read and has not marked yet
    holds,      \* what each pass took and has not asked about yet
    place,      \* in memory: the last referral given
    done        \* in memory: at the end, resting a day

vars == <<made, paid, credited, taken, rests, today, read, holds, place, done>>

Range(s) == {s[i] : i \in DOMAIN s}

TypeOK ==
    /\ made \in 0..Cardinality(Referrals)
    /\ paid \subseteq 1..made /\ credited \subseteq paid
    /\ Range(taken) \subseteq 1..made /\ Len(taken) = Cardinality(Range(taken))
    /\ rests \subseteq Range(taken)
    /\ today \in [Referrals -> 0..2]
    /\ \A p \in Planes : Range(read[p]) \subseteq 1..made /\ holds[p] \subseteq 1..made
    /\ place \in [Planes -> 0..Cardinality(Referrals)]
    /\ done \in [Planes -> BOOLEAN]

Init ==
    /\ made = 0 /\ paid = {} /\ credited = {}
    /\ taken = <<>> /\ rests = {}
    /\ today = [r \in Referrals |-> 0]
    /\ read = [p \in Planes |-> <<>>]
    /\ holds = [p \in Planes |-> {}]
    /\ place = [p \in Planes |-> 0]
    /\ done = [p \in Planes |-> FALSE]

InOrder(S) == SelectSeq([i \in 1..Cardinality(Referrals) |-> i], LAMBDA r : r \in S)
First(s) == SubSeq(s, 1, IF Len(s) < Limit THEN Len(s) ELSE Limit)

Waiting == (1..made) \ credited

\* Whom a pass that reads the marks takes.
Due ==
    LET free == Waiting \ rests IN
    First(IF LongestFirst
            THEN InOrder(free \ Range(taken)) \o SelectSeq(taken, LAMBDA r : r \in free)
            ELSE InOrder(free))

\* And one that goes by its place in memory.
Page(p) == First(InOrder({r \in Waiting : r > place[p]}))

Gives(p, s) ==
    /\ holds' = [holds EXCEPT ![p] = Range(s)]
    /\ today' = [r \in Referrals |-> IF r \in Range(s) /\ today[r] < 2 THEN today[r] + 1 ELSE today[r]]

Marks(s) ==
    /\ taken' = SelectSeq(taken, LAMBDA r : r \notin Range(s)) \o s
    /\ rests' = rests \cup Range(s)

Free(p) == holds[p] = {} /\ read[p] = <<>>

Take(p) ==
    /\ OnReferral /\ OneStep /\ Free(p) /\ Due # <<>>
    /\ Gives(p, Due) /\ Marks(Due)
    /\ UNCHANGED <<made, paid, credited, read, place, done>>

Read(p) ==
    /\ OnReferral /\ ~OneStep /\ Free(p) /\ Due # <<>>
    /\ read' = [read EXCEPT ![p] = Due]
    /\ UNCHANGED <<made, paid, credited, taken, rests, today, holds, place, done>>

Mark(p) ==
    /\ read[p] # <<>>
    /\ Gives(p, read[p]) /\ Marks(read[p])
    /\ read' = [read EXCEPT ![p] = <<>>]
    /\ UNCHANGED <<made, paid, credited, place, done>>

\* As it was: a page from the place in memory, and after the last page a day of rest.
Walk(p) ==
    /\ ~OnReferral /\ Free(p) /\ ~done[p] /\ Waiting # {}
    /\ Gives(p, Page(p))
    /\ LET last == Waiting \ ((1..place[p]) \cup Range(Page(p))) = {} IN
        /\ done' = [done EXCEPT ![p] = last]
        /\ place' = [place EXCEPT ![p] = IF last THEN 0 ELSE Page(p)[Len(Page(p))]]
    /\ UNCHANGED <<made, paid, credited, taken, rests, read>>

\* Stripe says whether the team has paid.
Ask(p, r) ==
    /\ r \in holds[p]
    /\ holds' = [holds EXCEPT ![p] = @ \ {r}]
    /\ credited' = credited \cup ({r} \cap paid)
    /\ UNCHANGED <<made, paid, taken, rests, today, read, place, done>>

\* Stripe refuses, or does not answer in time.
Fails(p, r) ==
    /\ r \in holds[p]
    /\ holds' = [holds EXCEPT ![p] = @ \ {r}]
    /\ UNCHANGED <<made, paid, credited, taken, rests, today, read, place, done>>

\* A control plane stops and starts again: what it had in memory is gone.
Restart(p) ==
    /\ read' = [read EXCEPT ![p] = <<>>]
    /\ holds' = [holds EXCEPT ![p] = {}]
    /\ place' = [place EXCEPT ![p] = 0]
    /\ done' = [done EXCEPT ![p] = FALSE]
    /\ UNCHANGED <<made, paid, credited, taken, rests, today>>

\* A day has passed since the referral was taken. In any order, as two control planes' clocks may differ.
DayOver(r) ==
    /\ today[r] > 0
    /\ today' = [today EXCEPT ![r] = 0]
    /\ rests' = rests \ {r}
    /\ UNCHANGED <<made, paid, credited, taken, read, holds, place, done>>

RestOver(p) ==
    /\ done[p]
    /\ done' = [done EXCEPT ![p] = FALSE]
    /\ UNCHANGED <<made, paid, credited, taken, rests, today, read, holds, place>>

SignUp ==
    /\ made < Cardinality(Referrals)
    /\ made' = made + 1
    /\ UNCHANGED <<paid, credited, taken, rests, today, read, holds, place, done>>

Pay(r) ==
    /\ r \in (1..made) \ paid
    /\ paid' = paid \cup {r}
    /\ UNCHANGED <<made, credited, taken, rests, today, read, holds, place, done>>

\* Stripe's event, which may never arrive.
Event(r) ==
    /\ r \in paid \ credited
    /\ credited' = credited \cup {r}
    /\ UNCHANGED <<made, paid, taken, rests, today, read, holds, place, done>>

Pass(p) == Take(p) \/ Read(p) \/ Mark(p) \/ Walk(p)

Next ==
    \/ \E p \in Planes : Pass(p) \/ Restart(p) \/ RestOver(p)
    \/ \E p \in Planes, r \in Referrals : Ask(p, r) \/ Fails(p, r)
    \/ \E r \in Referrals : DayOver(r) \/ Pay(r) \/ Event(r)
    \/ SignUp

\* Of a referral taken time and again, some time the answer comes: not every pass is cut short just before it.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ \A p \in Planes : WF_vars(Pass(p)) /\ WF_vars(RestOver(p))
    /\ \A r \in Referrals : WF_vars(DayOver(r)) /\ SF_vars(\E p \in Planes : Ask(p, r))

(* No referral is taken twice within a day, whoever takes it. *)
OnceADay == \A r \in Referrals : today[r] <= 1

(* One that is credited is never taken. *)
OnlyWaiting == [][\A r \in credited : today'[r] <= today[r]]_vars

(* Whoever has paid is credited in the end, with no event and however often control planes start again. *)
PaidIsCredited == \A r \in Referrals : r \in paid ~> r \in credited
=============================================================================
