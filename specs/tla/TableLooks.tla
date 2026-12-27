----------------------------- MODULE TableLooks -----------------------------
(***************************************************************************)
(* What a router's look at its routing table sees while another caller     *)
(* reads a change to it (`Watched` in bins/router/src/watched.rs), and     *)
(* whom that turns away: whoever is let in only when the table lists them. *)
(* The other models of the router have a look see the newest table there   *)
(* is; this one is about the moment it does not.                           *)
(*                                                                         *)
(* The agent puts one table after another in place, each listing the one   *)
(* who asks or not. A look is the steps `Watched::look` takes: it notes      *)
(* which table is in place, compares that with the one kept, and where     *)
(* they differ takes the lock under which one caller at a time reads the   *)
(* change. Where another holds it, `current` makes do with the table kept  *)
(* before the change, and `fresh` waits. A table is read a moment after it *)
(* was noted, and may be a newer one by then.                              *)
(*                                                                         *)
(* What comes here is one of these, and what the table lists and what it   *)
(* means to be turned away (`closed`) differ:                              *)
(* - "header": a connection that starts with a PROXY header, closed unless *)
(*   its sender is an edge server (`passes_here` in edge.rs, decision 0086)*)
(* - "crossed": a call another server's router brought, 403 unless that    *)
(*   server runs the calling app (`answer` in calls.rs, decision 0167)     *)
(* - "call": an app's call, refused unless a network holds both apps       *)
(*   (`look` in calls.rs)                                                  *)
(* - "host": a TLS connection for a host this server has no route for,     *)
(*   answered here with no certificate for it unless the table passes the  *)
(*   host on (`passed_on` in edge.rs)                                      *)
(* - "share": a connection from an address that holds its share of them,   *)
(*   closed unless it is a server of the team's (connections.rs)           *)
(* - "forwarded": a request with an `X-Forwarded-For`, which is not        *)
(*   believed unless a forwarder sent it (`trusted` in state.rs)           *)
(* - "challenge": an authority's, for a host this server has no route for, *)
(*   404 unless the table passes the host on (challenges.rs)               *)
(* - "person", "token", "link", "session": a request for a project that    *)
(*   asks who comes, turned away unless its access names the person, it    *)
(*   has the bypass token, a key the grant or share link was signed under  *)
(*   is named, or sign-in is (`judge` in preview.rs)                       *)
(* - "address": a request for a project with a firewall, refused unless    *)
(*   that lets its address in (`screen` in firewall.rs)                    *)
(* A project's gate also meets a table that no longer has the project at   *)
(* the host it was asked for (`gone`): one with none of its rules, which   *)
(* says nothing of who may come.                                           *)
(* - "request": any other, or a connection, for a route the table has,     *)
(*   which is answered whatever the table says of who sent it.             *)
(*                                                                         *)
(* Mode "again": whoever the first look does not find listed gets a second *)
(* one, which waits; the one look a "forwarded" gets waits itself. Those   *)
(* in Once are decided by one look that waits for nobody. "waits": the     *)
(* look itself waits, whoever asks. "trusts": whoever comes is let in when *)
(* the first look could not be sure. "gone": as "again", but a second look *)
(* that finds the project gone lets in whoever comes, as no rule is left.  *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Mode,
    Once,       \* what is decided by one look that waits for nobody
    Writes      \* how many times the agent writes a table

Gated == {"person", "token", "link", "session", "address"}
Listed == {"header", "crossed", "call", "host", "share", "forwarded", "challenge"} \cup Gated
Asks == Listed \cup {"request"}
\* Every step reads only whether what came is in Once, is gated, or is one of these two: the rest of a kind go as
\* "header" and "person" do, so one of each is tried, and all in Once.
Tried == Once \cup {"header", "forwarded", "person", "request"}

ASSUME Mode \in {"again", "waits", "trusts", "gone"} /\ Once \subseteq Listed /\ Writes \in Nat

VARIABLES
    file,       \* the table in place: which one it is, and whether it lists who asks
    kept,       \* the table this router keeps, by the note taken before it was read
    lock,       \* who reads a change now
    look,       \* where each caller's look is, what it noted and which table it has
    asks,       \* what came here
    second,     \* whether its look is the second one
    end,        \* what became of it
    always,     \* whether every table in place since it came lists who asks
    ever,       \* whether the table kept as it came, one just read to be kept, or one in place since lists who asks
    changed     \* whether the table kept as it came was not the one in place, or one was written since

vars == <<file, kept, lock, look, asks, second, end, always, ever, changed>>

Callers == {"it", "other"}
Tables == [n: 0..Writes, lists: BOOLEAN, gone: BOOLEAN]
Places == {"away", "note", "compare", "try", "blocked", "under", "read", "keep"}

TypeOK ==
    /\ file \in Tables /\ kept \in Tables
    /\ lock \in Callers \cup {"free"}
    /\ look \in [Callers -> [at: Places, noted: 0..Writes, has: Tables]]
    /\ asks \in Asks
    /\ second \in BOOLEAN /\ always \in BOOLEAN /\ ever \in BOOLEAN /\ changed \in BOOLEAN
    /\ end \in {"none", "in", "closed", "answered"}

Init ==
    /\ file \in [n: {0}, lists: BOOLEAN, gone: {FALSE}] /\ kept = file
    /\ lock = "free"
    /\ look = [c \in Callers |-> [at |-> "away", noted |-> 0, has |-> file]]
    /\ asks \in Tried
    /\ second = FALSE /\ end = "none"
    /\ always = FALSE /\ ever = FALSE /\ changed = FALSE

Here == look["it"].at # "away"

\* The agent puts the next table in place, whole.
Write ==
    /\ file.n < Writes
    /\ \E lists, gone \in BOOLEAN :
        /\ gone => asks \in Gated /\ ~lists
        /\ file' = [n |-> file.n + 1, lists |-> lists, gone |-> gone]
        /\ always' = (always /\ lists)
        /\ ever' = (ever \/ (Here /\ lists))
        /\ changed' = (changed \/ Here)
    /\ UNCHANGED <<kept, lock, look, asks, second, end>>

\* A connection, a call or a request comes, and is looked up.
Comes ==
    /\ end = "none" /\ ~Here
    /\ look' = [look EXCEPT !["it"].at = "note"]
    /\ always' = file.lists
    /\ ever' = (file.lists \/ kept.lists \/ (look["other"].at = "keep" /\ look["other"].has.lists))
    /\ changed' = (file.n # kept.n)
    /\ UNCHANGED <<file, kept, lock, asks, second, end>>

\* Any other caller looks, as every request does, again and again.
OtherLooks ==
    /\ look["other"].at = "away"
    /\ look' = [look EXCEPT !["other"].at = "note"]
    /\ UNCHANGED <<file, kept, lock, asks, second, end, always, ever, changed>>

Note(c) ==
    /\ look[c].at = "note"
    /\ look' = [look EXCEPT ![c].noted = file.n, ![c].at = "compare"]
    /\ UNCHANGED <<file, kept, lock, asks, second, end, always, ever, changed>>

\* The look of `c` ends with `table`. `sure`: not one kept from before a change that another caller is reading.
Ends(c, table, sure) ==
    LET looksAgain == Mode \in {"again", "gone"} /\ asks \in Listed \ (Once \cup {"forwarded"}) /\ ~second /\ ~table.lists IN
    IF c = "other"
    THEN look' = [look EXCEPT ![c].at = "away", ![c].has = table] /\ UNCHANGED <<second, end>>
    ELSE IF looksAgain
    THEN look' = [look EXCEPT ![c].at = "note", ![c].has = table] /\ second' = TRUE /\ UNCHANGED end
    ELSE /\ look' = [look EXCEPT ![c].at = "away", ![c].has = table]
         /\ end' = CASE asks = "request" -> "answered"
                     [] table.lists \/ (Mode = "trusts" /\ ~sure) \/ (Mode = "gone" /\ table.gone) -> "in"
                     [] OTHER -> "closed"
         /\ UNCHANGED second

Compare(c) ==
    /\ look[c].at = "compare"
    /\ IF look[c].noted = kept.n
       THEN Ends(c, kept, TRUE)
       ELSE look' = [look EXCEPT ![c].at = "try", ![c].has = kept] /\ UNCHANGED <<second, end>>
    /\ UNCHANGED <<file, kept, lock, asks, always, ever, changed>>

Waits(c) ==
    c = "it" /\ (second \/ Mode = "waits" \/ (Mode \in {"again", "gone"} /\ asks = "forwarded" /\ asks \notin Once))

Try(c) ==
    /\ look[c].at = "try"
    /\ IF lock = "free"
       THEN lock' = c /\ look' = [look EXCEPT ![c].at = "under"] /\ UNCHANGED <<second, end>>
       ELSE /\ UNCHANGED lock
            /\ IF Waits(c)
               THEN look' = [look EXCEPT ![c].at = "blocked"] /\ UNCHANGED <<second, end>>
               ELSE Ends(c, look[c].has, FALSE)
    /\ UNCHANGED <<file, kept, asks, always, ever, changed>>

Unblocked(c) ==
    /\ look[c].at = "blocked" /\ lock = "free"
    /\ lock' = c /\ look' = [look EXCEPT ![c].at = "under"]
    /\ UNCHANGED <<file, kept, asks, second, end, always, ever, changed>>

\* Another caller may have read this change while this one looked.
Under(c) ==
    /\ look[c].at = "under"
    /\ IF look[c].noted = kept.n
       THEN lock' = "free" /\ Ends(c, kept, TRUE)
       ELSE look' = [look EXCEPT ![c].at = "read"] /\ UNCHANGED <<lock, second, end>>
    /\ UNCHANGED <<file, kept, asks, always, ever, changed>>

Read(c) ==
    /\ look[c].at = "read"
    /\ look' = [look EXCEPT ![c].at = "keep", ![c].has = file]
    /\ UNCHANGED <<file, kept, lock, asks, second, end, always, ever, changed>>

Keep(c) ==
    /\ look[c].at = "keep"
    /\ kept' = [look[c].has EXCEPT !.n = look[c].noted]
    /\ lock' = "free"
    /\ Ends(c, look[c].has, TRUE)
    /\ UNCHANGED <<file, asks, always, ever, changed>>

Step(c) == Note(c) \/ Compare(c) \/ Try(c) \/ Unblocked(c) \/ Under(c) \/ Read(c) \/ Keep(c)

Next == Write \/ Comes \/ OtherLooks \/ \E c \in Callers : Step(c)

\* Whoever waits for the lock gets it in the end, however often others take it before.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Comes)
    /\ \A c \in Callers : WF_vars(Step(c)) /\ SF_vars(Unblocked(c))

\* Nobody is turned away whom every table lists from the moment they came.
ListedNeverClosed == end = "closed" => ~always

\* Nobody is let in whom neither the table this router had as they came nor any newer one lists.
StrangersClosed == end = "in" => ever

\* A request for a route the table has is looked up without waiting for a change being read.
RequestsNeverWait == asks = "request" => look["it"].at # "blocked"

\* Nothing waits where the table has not changed.
WaitsOnlyForAChange == look["it"].at = "blocked" => changed

\* Whatever comes is let in, closed or answered.
Decided == <>(end # "none")
=============================================================================
