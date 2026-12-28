-------------------------- MODULE AppMemoryClaims --------------------------
(* What must never happen to the memory an app has set aside, and what must *)
(* in the end: `AppMemory` is what happens.                                 *)
EXTENDS AppMemory

\* No server has promised more than it has, counting what is set aside and what moves have booked.
RoomKept == \A s \in Servers : Promised(s) <= Cap[s]

\* A change of figure never stops the live version: its process is held to no less than it uses.
NeverStopped == used <= limit

\* No less is set aside for the app than its live version went live with. A version rolled back to has what production
\* had then, and one that got another server since, with another figure, has that. One that the target of a move built
\* goes live with what is set aside where the app is placed, which is less than it was built with until the switch.
NeverLess == aside >= floor

\* An agent is never told to hold the live version to more than is set aside.
ToldWithin == Told <= aside

\* What is set aside changes on the app's server only to the figure of the deploy that has the say: as it is handed out,
\* or once it is live. No older one changes it, and no report of one.
NewestDecides ==
    [][(aside' # aside /\ place' = place) =>
          \/ live = by /\ aside' = given[by]
          \/ state[by'] = "waits" /\ state'[by'] = "builds" /\ aside' = given'[by']]_vars

\* A deploy gets the figure the setting says as it is handed out, unless a move holds room for the app then or the
\* deploy is older than the one with the say. A move for memory books that figure.
SettingApplies ==
    [][/\ \A d \in Deploys : (state[d] = "waits" /\ state'[d] = "builds" /\ ~Moving /\ d >= by) => given'[d] = wanted
       /\ (~Moving /\ move'.memory) => move'.figure = wanted]_vars

\* No move that the autoscaler books hands a deploy that waited for memory then the figure the app has: once it is handed
\* out, it has the one the setting says.
KeepsWaiting ==
    [][\A d \in Deploys : (state[d] = "waits" /\ state'[d] = "builds" /\ d = move.over) => given'[d] = wanted]_vars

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
\* room but those that cancelled a move for it. Built for a move that was cancelled, it has what the app had.
Rests ==
    /\ ~Moving
    /\ \/ live = made /\ aside = Holds(made) /\ limit = aside
       \/ state[made] = "failed"
       \/ state[made] = "ready" /\ back /\ limit >= aside
       \/ Short /\ \A s \in Servers \ {place} : HasRoom(s, wanted) => s \in refused

\* Once nobody changes the setting (deploys, drains and failures end by themselves), it comes to rest there.
ComesToRest == <>[][UNCHANGED wanted]_wanted => <>[]Rests

\* A process comes to be held to what the agent is told, unless it uses that much or more.
HeldInTime == limit # Told ~> (limit = Told \/ used >= Told)
=============================================================================
