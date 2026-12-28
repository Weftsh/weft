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
(*   and, where the table lists that server's key, signed it. It comes in  *)
(*   two steps: at its first byte a sender the table does not list is      *)
(*   closed; the look that decides is made once the whole of it is there,  *)
(*   and takes from one table both whether the sender is listed and        *)
(*   whether with a key (`vouched` in edge.rs, decision 0167)              *)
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
(* "apart": as "again", but a whole header is asked only for the key its   *)
(* sender is listed with: that it is listed was the first byte's table's.  *)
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

ASSUME Mode \in {"again", "waits", "trusts", "gone", "apart"} /\ Once \subseteq Listed /\ Writes \in Nat

VARIABLES
    file,       \* the table in place: which one it is, and whether it lists who asks
    kept,       \* the table this router keeps, by the note taken before it was read
    lock,       \* who reads a change now
    look,       \* where each caller's look is, what it noted and which table it has
    asks,       \* what came here
    signed,     \* whether the header that came is signed with its sender's key
    part,       \* how much of a header there is: its "first" byte, that one looked up ("held"), or the "whole" of it
    second,     \* whether its look is the second one
    end,        \* what became of it
    always,     \* whether every table in place since it came lists who asks
    ever,       \* whether the table kept as it came, one just read to be kept, or one in place since lists who asks;
                \* for a header, since the whole of it was there
    keyless,    \* whether a table in place since it came, or since the whole of a header did, lists who asks with no key
    changed     \* whether the table kept as it came was not the one in place, or one was written since

came == <<asks, signed>>
seen == <<always, ever, keyless, changed>>
vars == <<file, kept, lock, look, came, part, second, end, seen>>

Callers == {"it", "other"}
Tables == [n: 0..Writes, lists: BOOLEAN, keyed: BOOLEAN, gone: BOOLEAN]
\* A look keeps the table it has, and what it noted, only while a later step reads them: `None` and `At` are the rest.
None == [n |-> 0, lists |-> FALSE, keyed |-> FALSE, gone |-> FALSE]
At(place) == [at |-> place, noted |-> 0, has |-> None]
Places == {"away", "note", "compare", "try", "blocked", "under", "read", "keep"}

TypeOK ==
    /\ file \in Tables /\ kept \in Tables
    /\ lock \in Callers \cup {"free"}
    /\ look \in [Callers -> [at: Places, noted: 0..Writes, has: Tables]]
    /\ asks \in Asks /\ signed \in BOOLEAN /\ part \in {"first", "held", "whole"}
    /\ second \in BOOLEAN /\ always \in BOOLEAN /\ ever \in BOOLEAN /\ keyless \in BOOLEAN /\ changed \in BOOLEAN
    /\ end \in {"none", "in", "closed", "answered"}

Init ==
    /\ asks \in Tried /\ signed \in (IF asks = "header" THEN BOOLEAN ELSE {FALSE})
    /\ file \in [n: {0}, lists: BOOLEAN, keyed: IF asks = "header" THEN BOOLEAN ELSE {FALSE}, gone: {FALSE}]
    /\ kept = file
    /\ lock = "free"
    /\ look = [c \in Callers |-> At("away")]
    /\ part = "first" /\ second = FALSE /\ end = "none"
    /\ always = FALSE /\ ever = FALSE /\ keyless = FALSE /\ changed = FALSE

Here == look["it"].at # "away"
Came == Here \/ part = "held"

\* Whether `table` alone has who asks let in.
Welcomes(table) == table.lists /\ (table.keyed => signed)

\* The agent puts the next table in place, whole. Nothing here goes on after the end, which nothing after it changes.
Write ==
    /\ file.n < Writes /\ end = "none"
    /\ \E lists, keyed, gone \in BOOLEAN :
        /\ keyed => asks = "header"
        /\ gone => asks \in Gated /\ ~lists
        /\ file' = [n |-> file.n + 1, lists |-> lists, keyed |-> keyed, gone |-> gone]
        /\ always' = (always /\ Welcomes(file'))
        /\ ever' = (ever \/ (Here /\ lists))
        /\ keyless' = (keyless \/ (Here /\ lists /\ ~keyed))
        /\ changed' = (changed \/ Came)
    /\ UNCHANGED <<kept, lock, look, came, part, second, end>>

\* The tables from before now that a look may still go by.
Before == {kept} \cup (IF look["other"].at = "keep" THEN {look["other"].has} ELSE {})

\* A look begins, and with it what is remembered of the tables it may see.
Begins ==
    /\ look' = [look EXCEPT !["it"].at = "note"]
    /\ ever' = \E table \in Before \cup {file} : table.lists
    /\ keyless' = (file.lists /\ ~file.keyed)
    /\ UNCHANGED <<file, kept, lock, came, second, end>>

\* A connection, a call or a request comes, and is looked up. A header with no signature is not welcome yet where a table
\* from before now lists its sender with a key: that table is gone by.
Comes ==
    /\ end = "none" /\ ~Here /\ part = "first"
    /\ always' = (Welcomes(file) /\ \A table \in Before : table.lists => Welcomes(table))
    /\ changed' = (file.n # kept.n)
    /\ Begins /\ UNCHANGED part

\* The rest of the header is there: a connection that never sends it is closed after ten seconds (`HELLO_WITHIN`).
Whole ==
    /\ part = "held" /\ part' = "whole"
    /\ Begins /\ UNCHANGED <<always, changed>>

\* Any other caller looks, as every request does, again and again.
OtherLooks ==
    /\ look["other"].at = "away" /\ end = "none"
    /\ look' = [look EXCEPT !["other"].at = "note"]
    /\ UNCHANGED <<file, kept, lock, came, part, second, end, seen>>

Note(c) ==
    /\ look[c].at = "note"
    /\ look' = [look EXCEPT ![c].noted = file.n, ![c].at = "compare"]
    /\ UNCHANGED <<file, kept, lock, came, part, second, end, seen>>

\* The look of `c` ends with `table`. `sure`: not one kept from before a change that another caller is reading.
Ends(c, table, sure) ==
    LET found == IF part = "whole" THEN table.keyed /\ (table.lists \/ Mode = "apart") ELSE table.lists
        looksAgain == Mode \in {"again", "gone", "apart"} /\ asks \in Listed \ (Once \cup {"forwarded"}) /\ ~second /\ ~found
        letsIn == CASE part # "whole" -> table.lists
                    [] Mode = "apart" -> table.keyed => signed
                    [] OTHER -> table.lists /\ (table.keyed => signed)
        in == letsIn \/ (Mode = "trusts" /\ ~sure) \/ (Mode = "gone" /\ table.gone)
    IN
    IF c = "other"
    THEN look' = [look EXCEPT ![c] = At("away")] /\ UNCHANGED <<part, second, end>>
    ELSE IF looksAgain
    THEN look' = [look EXCEPT ![c] = At("note")] /\ second' = TRUE /\ UNCHANGED <<part, end>>
    ELSE IF asks = "header" /\ part = "first" /\ in
    THEN look' = [look EXCEPT ![c] = At("away")] /\ part' = "held" /\ second' = FALSE /\ UNCHANGED end
    ELSE /\ look' = [look EXCEPT ![c] = At("away")]
         /\ end' = CASE asks = "request" -> "answered"
                     [] in -> "in"
                     [] OTHER -> "closed"
         /\ UNCHANGED <<part, second>>

Compare(c) ==
    /\ look[c].at = "compare"
    /\ IF look[c].noted = kept.n
       THEN Ends(c, kept, TRUE)
       ELSE look' = [look EXCEPT ![c].at = "try", ![c].has = IF c = "it" THEN kept ELSE None] /\ UNCHANGED <<part, second, end>>
    /\ UNCHANGED <<file, kept, lock, came, seen>>

Waits(c) ==
    c = "it" /\ (second \/ Mode = "waits" \/ (Mode \in {"again", "gone", "apart"} /\ asks = "forwarded" /\ asks \notin Once))

Try(c) ==
    /\ look[c].at = "try"
    /\ IF lock = "free"
       THEN lock' = c /\ look' = [look EXCEPT ![c].at = "under", ![c].has = None] /\ UNCHANGED <<part, second, end>>
       ELSE /\ UNCHANGED lock
            /\ IF Waits(c)
               THEN look' = [look EXCEPT ![c].at = "blocked", ![c].has = None] /\ UNCHANGED <<part, second, end>>
               ELSE Ends(c, look[c].has, FALSE)
    /\ UNCHANGED <<file, kept, came, seen>>

Unblocked(c) ==
    /\ end = "none" /\ look[c].at = "blocked" /\ lock = "free"
    /\ lock' = c /\ look' = [look EXCEPT ![c].at = "under", ![c].has = None]
    /\ UNCHANGED <<file, kept, came, part, second, end, seen>>

\* Another caller may have read this change while this one looked.
Under(c) ==
    /\ look[c].at = "under"
    /\ IF look[c].noted = kept.n
       THEN lock' = "free" /\ Ends(c, kept, TRUE)
       ELSE look' = [look EXCEPT ![c].at = "read"] /\ UNCHANGED <<lock, part, second, end>>
    /\ UNCHANGED <<file, kept, came, seen>>

Read(c) ==
    /\ look[c].at = "read"
    /\ look' = [look EXCEPT ![c].at = "keep", ![c].has = file]
    /\ UNCHANGED <<file, kept, lock, came, part, second, end, seen>>

Keep(c) ==
    /\ look[c].at = "keep"
    /\ kept' = [look[c].has EXCEPT !.n = look[c].noted]
    /\ lock' = "free"
    /\ Ends(c, look[c].has, TRUE)
    /\ UNCHANGED <<file, came, seen>>

Step(c) == end = "none" /\ (Note(c) \/ Compare(c) \/ Try(c) \/ Unblocked(c) \/ Under(c) \/ Read(c) \/ Keep(c))

Next == Write \/ Comes \/ Whole \/ OtherLooks \/ \E c \in Callers : Step(c)

\* Whoever waits for the lock gets it in the end, however often others take it before.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(Comes) /\ WF_vars(Whole)
    /\ \A c \in Callers : WF_vars(Step(c)) /\ SF_vars(Unblocked(c))

\* Nobody is turned away whom every table lists from the moment they came: for a header with no signature, with no key.
ListedNeverClosed == end = "closed" => ~always

\* Nobody is let in whom neither the table this router had as they came nor any newer one lists.
StrangersClosed == end = "in" => ever

\* A header with no signature is let in only by a table that lists its sender with no key, and never by one that a change
\* had replaced before the whole header was there.
UnsignedOnlyWithoutAKey == end = "in" /\ asks = "header" /\ ~signed => keyless

\* A request for a route the table has is looked up without waiting for a change being read.
RequestsNeverWait == asks = "request" => look["it"].at # "blocked"

\* Nothing waits where the table has not changed.
WaitsOnlyForAChange == look["it"].at = "blocked" => changed

\* Whatever comes is let in, closed or answered.
Decided == <>(end # "none")
=============================================================================
