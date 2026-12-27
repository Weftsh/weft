----------------------------- MODULE TableLooks -----------------------------
(***************************************************************************)
(* What a router's look at its routing table sees while another caller     *)
(* reads a change to it (`Watched` in bins/router/src/watched.rs), and     *)
(* whom that turns away: here a server that passes a visitor's connection  *)
(* on, believed about who connected only when the table lists it           *)
(* (`decide` in edge.rs, decision 0086). The other models of the router    *)
(* have a look see the newest table there is; this one is about the moment *)
(* it does not.                                                            *)
(*                                                                         *)
(* The agent puts one table after another in place, each listing the       *)
(* server or not. A look is the steps `Watched::look` takes: it notes      *)
(* which table is in place, compares that with the one kept, and where     *)
(* they differ takes the lock under which one caller at a time reads the   *)
(* change. Where another holds it, `current` makes do with the table kept  *)
(* before the change, and `fresh` waits. A table is read a moment after it *)
(* was noted, and may be a newer one by then.                              *)
(*                                                                         *)
(* Two come here from that server's address: a connection that starts with *)
(* a PROXY header ("header"), closed unless the server is listed, and a    *)
(* plain request ("request"), of which `may_pass` asks the same for every  *)
(* one there is, and which is answered either way.                         *)
(*                                                                         *)
(* Mode "again": a header from a server the first look does not find       *)
(* listed gets a second one, which waits. "once": it is closed by the      *)
(* first. "waits": the look itself waits, whoever asks. "trusts": it is    *)
(* let in when the first look could not be sure.                           *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Mode,
    Writes      \* how many times the agent writes a table

ASSUME Mode \in {"again", "once", "waits", "trusts"} /\ Writes \in Nat

VARIABLES
    file,       \* the table in place: which one it is, and whether it lists the server
    kept,       \* the table this router keeps, by the note taken before it was read
    lock,       \* who reads a change now
    look,       \* where each caller's look is, what it noted and which table it has
    asks,       \* what came here: a header or a request
    second,     \* whether its look is the second one
    end,        \* what became of it
    always,     \* whether every table in place since it came lists the server
    ever,       \* whether the table kept as it came, one just read to be kept, or one in place since lists the server
    changed     \* whether the table kept as it came was not the one in place, or one was written since

vars == <<file, kept, lock, look, asks, second, end, always, ever, changed>>

Callers == {"it", "other"}
Tables == [n: 0..Writes, lists: BOOLEAN]
Places == {"away", "note", "compare", "try", "blocked", "under", "read", "keep"}

TypeOK ==
    /\ file \in Tables /\ kept \in Tables
    /\ lock \in Callers \cup {"free"}
    /\ look \in [Callers -> [at: Places, noted: 0..Writes, has: Tables]]
    /\ asks \in {"header", "request"}
    /\ second \in BOOLEAN /\ always \in BOOLEAN /\ ever \in BOOLEAN /\ changed \in BOOLEAN
    /\ end \in {"none", "in", "closed", "answered"}

Init ==
    /\ file \in [n: {0}, lists: BOOLEAN] /\ kept = file
    /\ lock = "free"
    /\ look = [c \in Callers |-> [at |-> "away", noted |-> 0, has |-> file]]
    /\ asks \in {"header", "request"}
    /\ second = FALSE /\ end = "none"
    /\ always = FALSE /\ ever = FALSE /\ changed = FALSE

Here == look["it"].at # "away"

\* The agent puts the next table in place, whole.
Write ==
    /\ file.n < Writes
    /\ \E lists \in BOOLEAN :
        /\ file' = [n |-> file.n + 1, lists |-> lists]
        /\ always' = (always /\ lists)
        /\ ever' = (ever \/ (Here /\ lists))
        /\ changed' = (changed \/ Here)
    /\ UNCHANGED <<kept, lock, look, asks, second, end>>

\* A connection or a request from the server's address comes, and is looked up.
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
    LET looksAgain == Mode = "again" /\ asks = "header" /\ ~second /\ ~table.lists IN
    IF c = "other"
    THEN look' = [look EXCEPT ![c].at = "away", ![c].has = table] /\ UNCHANGED <<second, end>>
    ELSE IF looksAgain
    THEN look' = [look EXCEPT ![c].at = "note", ![c].has = table] /\ second' = TRUE /\ UNCHANGED end
    ELSE /\ look' = [look EXCEPT ![c].at = "away", ![c].has = table]
         /\ end' = CASE asks = "request" -> "answered"
                     [] table.lists \/ (Mode = "trusts" /\ ~sure) -> "in"
                     [] OTHER -> "closed"
         /\ UNCHANGED second

Compare(c) ==
    /\ look[c].at = "compare"
    /\ IF look[c].noted = kept.n
       THEN Ends(c, kept, TRUE)
       ELSE look' = [look EXCEPT ![c].at = "try", ![c].has = kept] /\ UNCHANGED <<second, end>>
    /\ UNCHANGED <<file, kept, lock, asks, always, ever, changed>>

Waits(c) == c = "it" /\ (second \/ Mode = "waits")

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
    /\ kept' = [n |-> look[c].noted, lists |-> look[c].has.lists]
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

\* No connection is closed that comes from a server every table lists from the moment it came.
ListedNeverClosed == end = "closed" => ~always

\* Nobody is let in whom neither the table this router had as they came nor any newer one lists.
StrangersClosed == end = "in" => ever

\* A request is asked about without waiting for a change being read.
RequestsNeverWait == asks = "request" => look["it"].at # "blocked"

\* Nothing waits where the table has not changed.
WaitsOnlyForAChange == look["it"].at = "blocked" => changed

\* Whatever comes is let in, closed or answered.
Decided == <>(end # "none")
=============================================================================
