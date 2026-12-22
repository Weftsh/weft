---------------------------- MODULE PrerenderCache ----------------------------
(***************************************************************************)
(* A build output's prerendered functions, cached by the router as Vercel  *)
(* caches them (decision 0148; bins/router/src/prerender.rs).              *)
(*                                                                         *)
(* Each key (a function, a path, a host and the query it is cached by; a   *)
(* page's other paths are keys of its group, and its other hosts are       *)
(* PrerenderHosts's to tell) has at most one stored entry: what a          *)
(* render saw of the app's data, and when the render started. Visitors ask *)
(* for a key: a key with no entry is rendered while they wait; a stale one *)
(* (past its expiration, or marked stale by a member of its group) is      *)
(* answered as it is and rendered again behind it.                         *)
(* The app asks for a key to be revalidated after changing its data, and   *)
(* is answered once the render is stored. A render that ends because its   *)
(* key expired, or because the app asked, marks the other keys of its      *)
(* group stale, as Vercel invalidates a group together. The app's data     *)
(* changes, and time passes.                                               *)
(*                                                                         *)
(* Mode "correct": one render of a key at a time (the router's lock per    *)
(* key); a revalidation waits for the lock and then renders, so what it    *)
(* stores was read after it was asked; and a render that a group mark      *)
(* started marks nothing. "unlocked": any request starts a render, however *)
(* many are on their way, and the last to end is stored. "skipping": a     *)
(* revalidation that finds a render on its way is answered by that render. *)
(* "pingpong": a render that a group mark started marks the group too.     *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Keys,               \* the keys of one group: a page and its page data, say
    MaxData,            \* how many times the app's data changes
    MaxTime,            \* how far the clock runs
    Expiration,         \* how many ticks an entry stays fresh
    MaxRevalidations,   \* how many times the app asks for a revalidation
    Mode

VARIABLES
    now,            \* the clock
    data,           \* the app's data, by its version
    entry,          \* entry[k]: the stored entry, or None
    inflight,       \* inflight[k]: the renders of k on their way
    owed,           \* owed[k]: the data the app was told a revalidation of k would show
    revalidations   \* how many times the app has asked

vars == <<now, data, entry, inflight, owed, revalidations>>

None == [v |-> 0, at |-> 0, stale |-> FALSE, missing |-> TRUE]
Causes == {"miss", "expired", "group", "revalidate"}
NoOne == MaxData + 1

Render(cause, owes) == [seen |-> data, at |-> now, cause |-> cause, owes |-> owes]

Init ==
    /\ now = 0
    /\ data = 0
    /\ entry = [k \in Keys |-> None]
    /\ inflight = [k \in Keys |-> {}]
    /\ owed = [k \in Keys |-> 0]
    /\ revalidations = 0

Missing(k) == entry[k].missing
Expired(k) == ~Missing(k) /\ now >= entry[k].at + Expiration
Stale(k) == ~Missing(k) /\ (Expired(k) \/ entry[k].stale)

\* Only one render of a key at a time, but in mode "unlocked".
MayStart(k) == inflight[k] = {} \/ Mode = "unlocked"

\* A visitor asks for k, which has no entry or a stale one: a render starts (the visitor waits for it, or is
\* answered with the stale entry). A visitor who finds a render on its way waits for it or takes the stale entry:
\* nothing changes.
Ask(k) ==
    /\ Missing(k) \/ Stale(k)
    /\ MayStart(k)
    /\ LET cause == IF Missing(k) THEN "miss" ELSE IF Expired(k) THEN "expired" ELSE "group"
       IN inflight' = [inflight EXCEPT ![k] = @ \cup {Render(cause, NoOne)}]
    /\ UNCHANGED <<now, data, entry, owed, revalidations>>

\* The app asks for k to be revalidated, after changing its data.
Revalidate(k) ==
    /\ revalidations < MaxRevalidations
    /\ revalidations' = revalidations + 1
    /\ IF Mode = "skipping" /\ inflight[k] # {}
        \* Answered by the render already on its way.
        THEN inflight' = [inflight EXCEPT ![k] = {[r EXCEPT !.owes = data] : r \in @}]
        \* Waits for the lock (enabled only once no render of k is on its way), then renders.
        ELSE /\ MayStart(k)
             /\ inflight' = [inflight EXCEPT ![k] = @ \cup {Render("revalidate", data)}]
    /\ UNCHANGED <<now, data, entry, owed>>

\* Whether a render that ends marks the rest of its group stale.
Marks(r) == r.cause \in {"expired", "revalidate"} \/ (Mode = "pingpong" /\ r.cause = "group")

\* A render of k ends: what it saw is stored, the app is answered if it asked, and the group is marked.
Finish(k, r) ==
    /\ r \in inflight[k]
    /\ inflight' = [inflight EXCEPT ![k] = @ \ {r}]
    /\ entry' = [j \in Keys |->
            IF j = k THEN [v |-> r.seen, at |-> r.at, stale |-> FALSE, missing |-> FALSE]
            ELSE IF Marks(r) /\ ~Missing(j) THEN [entry[j] EXCEPT !.stale = TRUE]
            ELSE entry[j]]
    /\ owed' = IF r.owes = NoOne THEN owed ELSE [owed EXCEPT ![k] = IF r.owes > @ THEN r.owes ELSE @]
    /\ UNCHANGED <<now, data, revalidations>>

Change ==
    /\ data < MaxData
    /\ data' = data + 1
    /\ UNCHANGED <<now, entry, inflight, owed, revalidations>>

Tick ==
    /\ now < MaxTime
    /\ now' = now + 1
    /\ UNCHANGED <<data, entry, inflight, owed, revalidations>>

Next ==
    \/ \E k \in Keys :
        \/ Ask(k) \/ Revalidate(k)
        \/ \E r \in inflight[k] : Finish(k, r)
    \/ Change
    \/ Tick

\* Renders end, and visitors keep asking.
Fairness == \A k \in Keys : WF_vars(\E r \in inflight[k] : Finish(k, r)) /\ WF_vars(Ask(k))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
Rendered == [seen : 0..MaxData, at : 0..MaxTime, cause : Causes, owes : 0..NoOne]

TypeOK ==
    /\ now \in 0..MaxTime
    /\ data \in 0..MaxData
    /\ \A k \in Keys :
        /\ entry[k].v \in 0..MaxData /\ entry[k].at \in 0..MaxTime
        /\ entry[k].stale \in BOOLEAN /\ entry[k].missing \in BOOLEAN
        /\ inflight[k] \subseteq Rendered
    /\ owed \in [Keys -> 0..MaxData]
    /\ revalidations \in 0..MaxRevalidations

\* One render of a key at a time: a crowd of visitors to a missing page renders it once.
OneRenderAtATime == \A k \in Keys : Cardinality(inflight[k]) <= 1

\* Once the app is told a revalidation is done, visitors see data at least as new as it had when it asked.
RevalidationShowsTheChange == \A k \in Keys : ~Missing(k) => entry[k].v >= owed[k]

\* A stored entry is never replaced by one that saw older data.
NeverOlder == [][\A k \in Keys : ~Missing(k) => entry'[k].v >= entry[k].v]_vars

\* Once time and the app stand still, rendering stops: a group's members do not keep marking each other stale.
EventuallyQuiet == <>[](\A k \in Keys : inflight[k] = {})
=============================================================================
