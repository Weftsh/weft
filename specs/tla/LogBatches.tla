----------------------------- MODULE LogBatches -----------------------------
(***************************************************************************)
(* The log lines servers send, kept by one transaction for each batch      *)
(* (decisions 0008 and 0053; `append_projects` in                          *)
(* crates/adapters/postgres/src/logs.rs).                                  *)
(*                                                                         *)
(* A stream is what is counted by itself: the lines of a project, or those *)
(* of one build. A batch adds its lines, each with the next number there   *)
(* is, then takes from each stream it names what is past the newest Keep   *)
(* of the lines it sees: its own, and those of the batches kept so far. It *)
(* locks each line it takes and lets go of all of them as it ends. It may  *)
(* stop at any step, and its server then sends it again.                   *)
(*                                                                         *)
(* Left out: that a project keeps its newest builds alone. The store looks *)
(* at that with the same kind of statement, only as a build starts.        *)
(*                                                                         *)
(* A line is its stream and its number.                                    *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets, Sequences

CONSTANTS
    Batches,
    Sends,      \* the streams of each batch's lines, in the order sent
    Before,     \* the lines there before any batch
    Keep,
    Falling,    \* the batches that go through their streams, and the lines of each, the other way round
    Last,       \* the batch that is sent once the others are kept
    Apart,      \* what is past the newest is counted for each stream by itself
    PassesBy,   \* a line another batch holds is left to it, not waited for
    Whole,      \* one transaction holds the whole batch
    MaxStops

VARIABLES
    at,         \* what each batch is doing: "adds", "trims", "kept"
    mine,       \* the lines it added
    todo,       \* the streams it has yet to trim
    left,       \* the lines its statement has yet to come to
    holds,      \* the lines it has locked
    table,      \* the lines there for everybody
    ever,       \* every line that was ever there for everybody
    next,       \* the next line's number: one that was given is never given again
    stops

vars == <<at, mine, todo, left, holds, table, ever, next, stops>>

Named(b) == {Sends[b][i] : i \in DOMAIN Sends[b]}
Of(lines, s) == {l \in lines : l[1] = s}
Newer(lines, l) == {m \in lines : m[2] > l[2]}
Newest(lines) == {l \in lines : Cardinality(Newer(lines, l)) < Keep}

Init ==
    /\ at = [b \in Batches |-> "adds"]
    /\ mine = [b \in Batches |-> {}]
    /\ todo = [b \in Batches |-> Named(b)]
    /\ left = [b \in Batches |-> {}]
    /\ holds = [b \in Batches |-> {}]
    /\ table = Before
    /\ ever = Before
    /\ next = Cardinality(Before) + 1
    /\ stops = 0

TypeOK ==
    /\ at \in [Batches -> {"adds", "trims", "kept"}]
    /\ \A b \in Batches : todo[b] \subseteq Named(b) /\ holds[b] \subseteq ever \cup mine[b]
    /\ table \subseteq ever
    /\ stops \in 0..MaxStops

\* Two lines never have one number, so nothing here waits for another batch.
Add(b) ==
    /\ at[b] = "adds" /\ Cardinality(mine[b]) < Len(Sends[b])
    /\ b = Last => \A q \in Batches \ {b} : at[q] = "kept"
    /\ LET line == <<Sends[b][Cardinality(mine[b]) + 1], next>> IN
        /\ mine' = [mine EXCEPT ![b] = @ \cup {line}]
        /\ table' = IF Whole THEN table ELSE table \cup {line}
        /\ ever' = IF Whole THEN ever ELSE ever \cup {line}
    /\ next' = next + 1
    /\ UNCHANGED <<at, todo, left, holds, stops>>

\* It sees what is there for everybody as it looks at the stream, and its own.
Look(b) ==
    /\ \/ at[b] = "adds" /\ Cardinality(mine[b]) = Len(Sends[b])
       \/ at[b] = "trims" /\ left[b] = {}
    /\ todo[b] # {}
    /\ LET s == CHOOSE x \in todo[b] : \A y \in todo[b] : IF b \in Falling THEN x >= y ELSE x <= y
           seen == table \cup mine[b]
           counted == IF Apart THEN Of(seen, s) ELSE UNION {Of(seen, t) : t \in Named(b)}
       IN /\ todo' = [todo EXCEPT ![b] = @ \ {s}]
          /\ left' = [left EXCEPT ![b] = Of(seen, s) \ Newest(counted)]
    /\ at' = [at EXCEPT ![b] = "trims"]
    /\ UNCHANGED <<mine, holds, table, ever, next, stops>>

NextLine(b) == CHOOSE l \in left[b] : \A m \in left[b] : IF b \in Falling THEN l[2] >= m[2] ELSE l[2] <= m[2]

HeldByAnother(b, l) == \E q \in Batches \ {b} : l \in holds[q]

Take(b) ==
    /\ at[b] = "trims" /\ left[b] # {}
    /\ LET l == NextLine(b)
           gone == l \notin table \cup mine[b]
       IN /\ HeldByAnother(b, l) => PassesBy
          /\ holds' = IF HeldByAnother(b, l) \/ gone THEN holds ELSE [holds EXCEPT ![b] = @ \cup {l}]
          /\ left' = [left EXCEPT ![b] = @ \ {l}]
    /\ UNCHANGED <<at, mine, todo, table, ever, next, stops>>

Commit(b) ==
    /\ at[b] = "trims" /\ todo[b] = {} /\ left[b] = {}
    /\ at' = [at EXCEPT ![b] = "kept"]
    /\ table' = (table \cup mine[b]) \ holds[b]
    /\ ever' = ever \cup mine[b]
    /\ holds' = [holds EXCEPT ![b] = {}]
    /\ UNCHANGED <<mine, todo, left, next, stops>>

\* Its control plane or its connection goes: nothing its transaction did stays, and its server sends it again.
Stop(b) ==
    /\ at[b] # "kept" /\ stops < MaxStops
    /\ stops' = stops + 1
    /\ at' = [at EXCEPT ![b] = "adds"]
    /\ mine' = [mine EXCEPT ![b] = {}]
    /\ todo' = [todo EXCEPT ![b] = Named(b)]
    /\ left' = [left EXCEPT ![b] = {}]
    /\ holds' = [holds EXCEPT ![b] = {}]
    /\ UNCHANGED <<table, ever, next>>

Step(b) == Add(b) \/ Look(b) \/ Take(b) \/ Commit(b)

AllKept == \A b \in Batches : at[b] = "kept"

Next == (\E b \in Batches : Step(b) \/ Stop(b)) \/ (AllKept /\ UNCHANGED vars)

Spec == Init /\ [][Next]_vars /\ \A b \in Batches : WF_vars(Step(b))

Streams == UNION {Named(b) : b \in Batches} \cup {l[1] : l \in Before}

WaitsFor(b, q) == q # b /\ left[b] # {} /\ NextLine(b) \in holds[q] /\ ~PassesBy

(* No batches wait for each other in a ring: Postgres ends one of such with "deadlock detected". *)
NoneInARing ==
    \A ring \in SUBSET Batches \ {{}} : \E b \in ring : \A q \in ring : ~WaitsFor(b, q)

(* The newest lines of each stream are there, whoever sent them and whatever was trimmed at the same moment. *)
NewestKept == \A s \in Streams : Newest(Of(ever, s)) \subseteq table

(* A batch sent again after it stopped half way leaves no line there twice. *)
NoneTwice ==
    \A s \in Streams :
        LET sent == {<<b, i>> \in UNION {{b} \X DOMAIN Sends[b] : b \in Batches} : Sends[b][i] = s}
        IN Cardinality(Of(ever, s)) <= Cardinality(Of(Before, s)) + Cardinality(sent)

EachIsKept == <>AllKept

(* What was passed by goes with the next batch that names the stream. *)
TrimmedInTheEnd == <>[](\A s \in Named(Last) : Cardinality(Of(table, s)) <= Keep)
=============================================================================
