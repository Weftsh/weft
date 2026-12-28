----------------------------- MODULE ServerTold -----------------------------
(***************************************************************************)
(* When a team is told, in `weft activity`, of a cloud server that Weft    *)
(* added, found, freed or destroyed (create_server, settle and             *)
(* destroy_server in crates/application/src/clouds.rs).                    *)
(*                                                                         *)
(* One server: its place is reserved in the store, the provider is asked   *)
(* to make it, and the store records it. A reservation whose answer never  *)
(* came is settled: the provider lists what it holds, then the store       *)
(* records the server or frees its place. Once retired, the provider is    *)
(* asked to destroy it, and the store forgets it. The provider and the     *)
(* store are never written in one step. Two control planes do this side by *)
(* side, and a person removes the server by hand, on any control plane.    *)
(* Between any two steps a write fails, or a control plane stops, and the  *)
(* account's owner may delete the machine at the provider.                 *)
(*                                                                         *)
(* Mode "correct": the store's step after the provider's answer brings its *)
(* entry, both or neither, and only if that step changed something.        *)
(* "split": the step first, its entry in an action after it. "blind": the  *)
(* entry is written whether or not the step changed anything.              *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Planes,     \* the control planes' own looks
    Person,     \* a person's removal, at whichever control plane it reached
    Faults,     \* how many writes fail, or control planes stop: keeps the model finite
    Mode

VARIABLES
    row,        \* the store's row: "none", "reserved" (no machine yet), "made" or "forgotten". An id is reserved once
    machine,    \* at the provider: "none" (never made), "running" or "gone"
    called,     \* its agent has called in, so it has a record
    retired,    \* its record is retired
    asked,      \* a person asked to remove it
    log,        \* log[w]: how many entries w there are
    recorded,   \* what gave the row its machine: "nothing", the provider's "answer" to Weft's own look or its "list", or
                \* the removal of a "person"
    forgot,     \* who took the row away: "nobody", "weft", "person", or "refused" for a create the provider refused
    pc,         \* pc[a]: what a is about to do; an entry's own name where it has yet to write that one ("split" alone)
    faults

vars == <<row, machine, called, retired, asked, log, recorded, forgot, pc, faults>>

Actors == Planes \cup {Person}
Words == {"added", "found", "freed", "destroyed"}
Asks == {"create", "record", "release"}

Init ==
    /\ row = "none"
    /\ machine = "none"
    /\ called = FALSE
    /\ retired = FALSE
    /\ asked = FALSE
    /\ log = [w \in Words |-> 0]
    /\ recorded = "nothing"
    /\ forgot = "nobody"
    /\ pc = [a \in Actors |-> "idle"]
    /\ faults = 0

Goes(a, to) == pc' = [pc EXCEPT ![a] = to]

\* The entry w of a step of a's in the store, which took or did not. A person's removal writes none.
Tells(a, w, took) ==
    LET says == a /= Person /\ Mode /= "split" /\ (took \/ Mode = "blind")
        owes == a /= Person /\ Mode = "split" /\ took
    IN
    /\ log' = IF says THEN [log EXCEPT ![w] = @ + 1] ELSE log
    /\ Goes(a, IF owes THEN w ELSE "idle")

(* ---- Making it ---- *)

\* CloudStore::reserve.
Reserve(p) ==
    /\ pc[p] = "idle" /\ row = "none"
    /\ row' = "reserved"
    /\ Goes(p, "create")
    /\ UNCHANGED <<machine, called, retired, asked, log, recorded, forgot, faults>>

\* The provider makes the machine and says so, refuses, or its answer is lost, with the machine made or not.
Create(p) ==
    /\ pc[p] = "create"
    /\ \/ machine' = "running" /\ Goes(p, "record")
       \/ machine' = machine /\ Goes(p, "release")
       \/ machine' \in {machine, "running"} /\ Goes(p, "idle")
    /\ UNCHANGED <<row, called, retired, asked, log, recorded, forgot, faults>>

\* The reservation of a create that was refused is let go. No entry of these four tells of it.
Release(p) ==
    /\ pc[p] = "release"
    /\ row' = "forgotten"
    /\ forgot' = "refused"
    /\ Goes(p, "idle")
    /\ UNCHANGED <<machine, called, retired, asked, log, recorded, faults>>

(* ---- Settling a reservation ---- *)

\* The provider lists what it holds, once no create can still be on its way (RESERVATION_SETTLES). One that no list has
\* though its agent called in is kept until it is retired (`kept_unlisted`).
List(a) ==
    /\ pc[a] = "idle" /\ row = "reserved"
    /\ a = Person => asked
    /\ \A p \in Planes : pc[p] \notin Asks
    /\ machine = "running" \/ ~called \/ retired
    /\ Goes(a, IF machine = "running" THEN "listed" ELSE "unlisted")
    /\ UNCHANGED <<row, machine, called, retired, asked, log, recorded, forgot, faults>>

\* The machine's id is recorded, after the provider's own answer or a list, on a row that is there and has none.
Record(a) ==
    LET took == row = "reserved" IN
    /\ pc[a] \in {"record", "listed"}
    /\ row' = IF took THEN "made" ELSE row
    /\ recorded' = IF took
                    THEN (IF a = Person THEN "person" ELSE IF pc[a] = "record" THEN "answer" ELSE "list")
                    ELSE recorded
    /\ Tells(a, IF pc[a] = "record" THEN "added" ELSE "found", took)
    /\ UNCHANGED <<machine, called, retired, asked, forgot, faults>>

\* The row is taken away: of a reservation that no list had, or of a server the provider destroyed or has no more.
Forget(a) ==
    LET took == row = IF pc[a] = "unlisted" THEN "reserved" ELSE "made" IN
    /\ pc[a] \in {"unlisted", "forget"}
    /\ row' = IF took THEN "forgotten" ELSE row
    /\ forgot' = IF took THEN (IF a = Person THEN "person" ELSE "weft") ELSE forgot
    /\ Tells(a, IF pc[a] = "unlisted" THEN "freed" ELSE "destroyed", took)
    /\ UNCHANGED <<machine, called, retired, asked, recorded, faults>>

(* ---- Destroying it ---- *)

\* A look, or a person, retires it: drained and empty, or never heard of (ServerStore::bury, for one that was recorded).
Retire ==
    /\ ~retired
    /\ row = "made" \/ (row = "reserved" /\ called)
    /\ retired' = TRUE
    /\ UNCHANGED <<row, machine, called, asked, log, recorded, forgot, pc, faults>>

StartDestroy(a) ==
    /\ pc[a] = "idle" /\ row = "made" /\ retired
    /\ a = Person => asked
    /\ Goes(a, "destroy")
    /\ UNCHANGED <<row, machine, called, retired, asked, log, recorded, forgot, faults>>

\* The provider destroys the machine, or has it no more; or it refuses, as often as it likes, one that runs. An answer
\* that is lost after it did is `Fails` before `Forget`.
Destroy(a) ==
    /\ pc[a] = "destroy"
    /\ \/ machine' = "gone" /\ Goes(a, "forget")
       \/ machine = "running" /\ machine' = machine /\ Goes(a, "idle")
    /\ UNCHANGED <<row, called, retired, asked, log, recorded, forgot, faults>>

(* ---- What happens meanwhile ---- *)

\* "split": the entry of a step that took.
Write(p) ==
    /\ pc[p] \in Words
    /\ log' = [log EXCEPT ![pc[p]] = @ + 1]
    /\ Goes(p, "idle")
    /\ UNCHANGED <<row, machine, called, retired, asked, recorded, forgot, faults>>

\* A write of a's fails, or its control plane stops: nothing of the step it was at is made, and nothing remembers it.
Fails(a) ==
    /\ pc[a] /= "idle" /\ faults < Faults
    /\ faults' = faults + 1
    /\ Goes(a, "idle")
    /\ UNCHANGED <<row, machine, called, retired, asked, log, recorded, forgot>>

CallsIn ==
    /\ machine = "running" /\ ~called
    /\ called' = TRUE
    /\ UNCHANGED <<row, machine, retired, asked, log, recorded, forgot, pc, faults>>

\* The account's owner deletes the machine at the provider.
Vanishes ==
    /\ machine = "running"
    /\ machine' = "gone"
    /\ UNCHANGED <<row, called, retired, asked, log, recorded, forgot, pc, faults>>

\* A person asks to remove it. They may give up half way, and ask again: `asked` stays.
PersonAsks ==
    /\ ~asked /\ row \in {"reserved", "made"}
    /\ asked' = TRUE
    /\ UNCHANGED <<row, machine, called, retired, log, recorded, forgot, pc, faults>>

\* The server is forgotten and nobody is at anything: a place to rest.
Rests ==
    /\ row = "forgotten"
    /\ \A a \in Actors : pc[a] = "idle"
    /\ UNCHANGED vars

Next ==
    \/ \E p \in Planes : Reserve(p) \/ Create(p) \/ Release(p) \/ Write(p)
    \/ \E a \in Actors : List(a) \/ Record(a) \/ Forget(a) \/ StartDestroy(a) \/ Destroy(a) \/ Fails(a)
    \/ Retire \/ CallsIn \/ Vanishes \/ PersonAsks
    \/ Rests

\* Control planes keep looking, and one does what it began. Nobody has to retire or remove a server, a person may stop
\* half way, and nothing has to fail.
Spec ==
    /\ Init /\ [][Next]_vars
    /\ \A p \in Planes :
        /\ WF_vars(Create(p)) /\ WF_vars(Record(p)) /\ WF_vars(Release(p)) /\ WF_vars(Write(p))
        /\ WF_vars(List(p)) /\ WF_vars(Forget(p)) /\ WF_vars(StartDestroy(p)) /\ WF_vars(Destroy(p))

-----------------------------------------------------------------------------
TypeOK ==
    /\ row \in {"none", "reserved", "made", "forgotten"}
    /\ machine \in {"none", "running", "gone"}
    /\ {called, retired, asked} \subseteq BOOLEAN
    /\ log \in [Words -> Nat]
    /\ recorded \in {"nothing", "answer", "list", "person"}
    /\ forgot \in {"nobody", "weft", "person", "refused"}
    /\ pc \in [Actors -> {"idle", "listed", "unlisted", "destroy", "forget"} \cup Asks \cup Words]
    /\ faults \in 0..Faults

ToldOfMaking == log["added"] + log["found"]
ToldOfEnd == log["freed"] + log["destroyed"]

\* The histories are kept: a claim that reads one that is not would hold for nothing.
HistoriesKept ==
    /\ row = "made" => recorded /= "nothing"
    /\ row = "forgotten" => forgot /= "nobody"

\* Whoever looks right after Weft recorded a server, or forgot one, finds the entry, and by its own word: "added" where
\* the provider answered, "found" where a list had it.
NeverUntold ==
    /\ recorded = "answer" => log["added"] > 0
    /\ recorded = "list" => log["found"] > 0
    /\ forgot = "weft" => ToldOfEnd > 0

\* No entry tells of what did not happen: a machine added or found that was never made (one the provider refused, say),
\* one destroyed that runs, or a place freed whose machine runs or was recorded. And none tells of a step that is no look
\* of Weft's own: a person's removal, or letting go of a create that was refused.
NeverUntrue ==
    /\ ToldOfMaking > 0 => machine /= "none"
    /\ log["destroyed"] > 0 => machine = "gone"
    /\ log["freed"] > 0 => machine /= "running" /\ recorded = "nothing"
    /\ recorded = "person" => ToldOfMaking = 0
    /\ forgot \in {"person", "refused"} => ToldOfEnd = 0

\* A server is told of once as it comes, and once as it goes.
NeverTwice == ToldOfMaking <= 1 /\ ToldOfEnd <= 1

\* A machine that was made is told of, or a person asked to remove it, or its owner deleted it before Weft knew of it.
MadeIsTold ==
    machine = "running" ~> (ToldOfMaking > 0 \/ asked \/ (machine = "gone" /\ recorded = "nothing"))

\* A retired server that is gone from the provider is told of as destroyed, or as freed where its row never had its
\* machine, or a person asked to remove it.
GoneIsTold ==
    (retired /\ machine = "gone") ~> (log["destroyed"] > 0 \/ (log["freed"] > 0 /\ recorded = "nothing") \/ asked)
=============================================================================
