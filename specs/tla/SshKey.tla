-------------------------------- MODULE SshKey --------------------------------
(***************************************************************************)
(* A server's SSH key, rotated and revoked (decision 0070,                 *)
(* crates/application/src/ssh_key.rs). The control plane keeps the one    *)
(* key it holds for a server in its store, changed by compare-and-set. The *)
(* server keeps the lines its sshd honours: the owner's own, and Weft's.   *)
(* Each SSH run signs in with a key, which the server must honour then,    *)
(* and later edits the server's lines whatever has happened since: a       *)
(* session that is open stays open.                                        *)
(*                                                                         *)
(* A rotation reads the key, makes a fresh one, adds it to the server      *)
(* signing in with the old one (the server may not honour a line added:    *)
(* its sshd may read another file), signs in with the new one to see that  *)
(* it works, and swaps old for new in the store. Having won, it removes    *)
(* the old key signing in with the old key itself; having lost, it removes *)
(* its own the same way. A rotation that finds no key (it was revoked)     *)
(* stores a fresh one and hands it to the owner to add by hand, as         *)
(* connecting does. A revocation reads the key, forgets it by              *)
(* compare-and-set (reading again when it lost, three times at most), and  *)
(* then removes it from the server signing in with it. A step that cannot  *)
(* sign in ends its run, as an unreachable server ends a request.          *)
(* SshKeyGivenUp.tla has Weft giving a key up by itself beside them.       *)
(*                                                                         *)
(* KeepOnly = TRUE: removing leaves only the new key among Weft's lines,   *)
(* as a tidy-up would (a revocation leaves none).                          *)
(* Unverified = TRUE: a rotation swaps without signing in with its new key.*)
(* DropWithNew = TRUE: a winning rotation removes the old key signing in   *)
(* with the new one.                                                       *)
(* NoUndo = TRUE: a rotation that lost leaves its key on the server.       *)
(* RemoveFirst = TRUE: a revocation removes the key from the server before *)
(* it forgets it.                                                          *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    Rotations,  \* the rotations that may run at once
    Revokes,    \* the revocations that may run at once
    Fresh,      \* Fresh[r]: the key rotation r makes
    First,      \* the key Weft holds at the start, which the server honours
    Own,        \* a line of the server's owner
    None,
    KeepOnly,
    Unverified,
    DropWithNew,
    NoUndo,
    RemoveFirst

Procs == Rotations \cup Revokes
Keys == {First} \cup {Fresh[r] : r \in Rotations}

VARIABLES
    store,      \* the key the control plane holds, or None
    lines,      \* the lines the server's sshd honours
    awaiting,   \* keys handed to the owner to add by hand, not added yet
    pc,         \* pc[p]: the step process p takes next
    old,        \* old[p]: the key p read
    tries       \* tries[p]: how often a revocation has read the key

vars == <<store, lines, awaiting, pc, old, tries>>

Init ==
    /\ store = First
    /\ lines = {First, Own}
    /\ awaiting = {}
    /\ pc = [p \in Procs |-> "load"]
    /\ old = [p \in Procs |-> None]
    /\ tries = [p \in Procs |-> 0]

Go(p, step) == pc' = [pc EXCEPT ![p] = step]

\* Signing in with key: the server honours it now, or the run ends here.
SignIn(p, key, next) == Go(p, IF key \in lines THEN next ELSE "done")

\* What a removal leaves of the server's lines.
Removing(key, keep) ==
    IF KeepOnly THEN (lines \ Keys) \cup (lines \cap keep) ELSE lines \ {key}

----------------------------------------------------------------------------
\* A rotation.

RLoad(r) ==
    /\ pc[r] = "load"
    /\ old' = [old EXCEPT ![r] = store]
    /\ Go(r, IF store = None THEN "reissue" ELSE "add")
    /\ UNCHANGED <<store, lines, awaiting, tries>>

\* No key to sign in with: a fresh one is stored, for the owner to add.
Reissue(r) ==
    /\ pc[r] = "reissue"
    /\ IF store = None
       THEN /\ store' = Fresh[r]
            /\ awaiting' = awaiting \cup {Fresh[r]}
       ELSE UNCHANGED <<store, awaiting>>
    /\ Go(r, "done")
    /\ UNCHANGED <<lines, old, tries>>

Add(r) ==
    /\ pc[r] = "add"
    /\ SignIn(r, old[r], "adding")
    /\ UNCHANGED <<store, lines, awaiting, old, tries>>

\* The line is written; the server may not honour it.
Adding(r) ==
    /\ pc[r] = "adding"
    /\ \/ lines' = lines \cup {Fresh[r]}
       \/ UNCHANGED lines
    /\ Go(r, "verify")
    /\ UNCHANGED <<store, awaiting, old, tries>>

Verify(r) ==
    /\ pc[r] = "verify"
    /\ IF Unverified THEN Go(r, "swap") ELSE SignIn(r, Fresh[r], "swap")
    /\ UNCHANGED <<store, lines, awaiting, old, tries>>

Swap(r) ==
    /\ pc[r] = "swap"
    /\ IF store = old[r]
       THEN /\ store' = Fresh[r]
            /\ Go(r, "drop")
       ELSE /\ UNCHANGED store
            /\ Go(r, IF NoUndo THEN "done" ELSE "undo")
    /\ UNCHANGED <<lines, awaiting, old, tries>>

Drop(r) ==
    /\ pc[r] = "drop"
    /\ SignIn(r, IF DropWithNew THEN Fresh[r] ELSE old[r], "dropping")
    /\ UNCHANGED <<store, lines, awaiting, old, tries>>

Dropping(r) ==
    /\ pc[r] = "dropping"
    /\ lines' = Removing(old[r], {Fresh[r]})
    /\ Go(r, "done")
    /\ UNCHANGED <<store, awaiting, old, tries>>

Undo(r) ==
    /\ pc[r] = "undo"
    /\ SignIn(r, Fresh[r], "undoing")
    /\ UNCHANGED <<store, lines, awaiting, old, tries>>

Undoing(r) ==
    /\ pc[r] = "undoing"
    /\ lines' = lines \ {Fresh[r]}
    /\ Go(r, "done")
    /\ UNCHANGED <<store, awaiting, old, tries>>

Rotate(r) ==
    RLoad(r) \/ Reissue(r) \/ Add(r) \/ Adding(r) \/ Verify(r) \/ Swap(r) \/ Drop(r) \/ Dropping(r)
        \/ Undo(r) \/ Undoing(r)

----------------------------------------------------------------------------
\* A revocation.

VLoad(v) ==
    /\ pc[v] = "load"
    /\ old' = [old EXCEPT ![v] = store]
    /\ tries' = [tries EXCEPT ![v] = @ + 1]
    /\ Go(v, IF store = None THEN "done" ELSE IF RemoveFirst THEN "remove" ELSE "forget")
    /\ UNCHANGED <<store, lines, awaiting>>

Forget(v) ==
    /\ pc[v] = "forget"
    /\ IF store = old[v]
       THEN /\ store' = None
            /\ Go(v, IF RemoveFirst THEN "done" ELSE "remove")
       ELSE /\ UNCHANGED store
            /\ Go(v, IF tries[v] < 3 THEN "load" ELSE "done")
    /\ UNCHANGED <<lines, awaiting, old, tries>>

Remove(v) ==
    /\ pc[v] = "remove"
    /\ SignIn(v, old[v], "removing")
    /\ UNCHANGED <<store, lines, awaiting, old, tries>>

Erasing(v) ==
    /\ pc[v] = "removing"
    /\ lines' = Removing(old[v], {})
    /\ Go(v, IF RemoveFirst THEN "forget" ELSE "done")
    /\ UNCHANGED <<store, awaiting, old, tries>>

Revoke(v) == VLoad(v) \/ Forget(v) \/ Remove(v) \/ Erasing(v)

----------------------------------------------------------------------------

\* The owner adds the key the dashboard shows them, while it is still the one Weft holds.
OwnerAdds ==
    /\ store \in awaiting
    /\ lines' = lines \cup {store}
    /\ awaiting' = awaiting \ {store}
    /\ UNCHANGED <<store, pc, old, tries>>

Next ==
    \/ \E r \in Rotations : Rotate(r)
    \/ \E v \in Revokes : Revoke(v)
    \/ OwnerAdds

Spec == Init /\ [][Next]_vars /\ \A r \in Rotations : WF_vars(Rotate(r)) /\ \A v \in Revokes : WF_vars(Revoke(v))

Done == \A p \in Procs : pc[p] = "done"

TypeOK ==
    /\ store \in Keys \cup {None}
    /\ lines \subseteq Keys \cup {Own}
    /\ awaiting \subseteq Keys
    /\ old \in [Procs -> Keys \cup {None}]
    /\ tries \in [Procs -> 0..3]

\* The key Weft holds is one the server honours, unless the owner has yet to add it.
NeverLockedOut == store \in Keys /\ store \notin awaiting => store \in lines

\* The owner's own line is never removed.
OthersKept == Own \in lines

\* Once every run has ended, the server honours no key of Weft's but the one it holds.
Tidy == Done => lines \cap Keys \subseteq {store}

\* Every run ends.
Ends == <>Done

=============================================================================
