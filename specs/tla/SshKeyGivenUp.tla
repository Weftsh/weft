---------------------------- MODULE SshKeyGivenUp ----------------------------
(***************************************************************************)
(* When Weft gives its SSH key to a server up by itself (decision 0251),   *)
(* beside the rotations and revocations of SshKey.tla.                     *)
(*                                                                         *)
(* An install over SSH stamps itself, reads the key, begins in one step of *)
(* the store that goes on only while that key is still held, signs in      *)
(* twice, runs its script, and says how it ended or is cut off. An install *)
(* by the script is stamped when it is made and run later or never. Either *)
(* starts the agent, which calls with the install's key until it has the   *)
(* server's own. A turn, on each control plane, forgets a key that is      *)
(* `Due` in one step, then takes its line off.                             *)
(*                                                                         *)
(* A stamp is the newest so far and one more: it orders what was stamped,  *)
(* and says nothing of time. Left out: a one-time password, and a call of  *)
(* the agent still on its way as the server is installed again, which      *)
(* InstallKey.tla has.                                                     *)
(*                                                                         *)
(* Mode breaks the rule, each in one way; "correct" is the design.         *)
(***************************************************************************)
EXTENDS SshKey

CONSTANTS
    Ssh,        \* the installs over SSH that may run at once
    Scripts,    \* the installs by the script
    Turns,      \* the control planes that take turns giving keys up
    Mode

Installs == Ssh \cup Scripts

VARIABLES
    at,         \* at[p]: the step an install or a turn takes next
    has,        \* has[p]: the key it read
    stamped,    \* the newest stamp handed out
    stamp,      \* stamp[p]: the stamp of an install, or of a rotation that found no key (0: none yet)
    mark,       \* the store: from which install on the key held counts
    keeps,      \* the store: the team said to keep the key held
    row,        \* row[i]: the store: how an install over SSH stands
    used,       \* the store: the newest install key accepted (decision 0180)
    sealed,     \* the store: the newest of those the server's own key has been used since
    agent,      \* the install the server's agent was started by, or None
    owns,       \* that agent has been handed the server's own key
    \* What the store does not know, for the claims alone:
    called,     \* the installs whose agent has called with the server's own key
    seen,       \* seen[r]: the installs made when rotation r read the key
    older,      \* the installs made before the rotation that made the key held saw that none was
    before,     \* the installs made before the key held was stored
    wanted,     \* the keys the team said to keep
    given,      \* the keys Weft gave up by itself
    left        \* those whose line it did not come to take off

keyVars == <<store, lines, awaiting, pc, old, tries>>
heldVars == <<mark, keeps, older, before, wanted>>
serverVars == <<used, sealed, agent, owns, called>>
allVars == <<keyVars, at, has, stamped, stamp, heldVars, row, serverVars, seen, given, left>>

GivingInit ==
    /\ Init
    /\ at = [p \in Installs \cup Turns |-> IF p \in Installs THEN "stamp" ELSE "look"]
    /\ has = [p \in Installs \cup Turns |-> None]
    /\ stamped = 0
    /\ stamp = [p \in Rotations \cup Installs |-> 0]
    /\ mark = 0
    /\ keeps \in BOOLEAN
    /\ row = [i \in Ssh |-> "none"]
    /\ used = 0 /\ sealed = 0
    /\ agent = None /\ owns = FALSE
    /\ called = {}
    /\ seen = [r \in Rotations |-> {}]
    /\ older = {} /\ before = {}
    /\ wanted = IF keeps THEN {First} ELSE {}
    /\ given = {} /\ left = {}

----------------------------------------------------------------------------
\* What the store keeps beside the key, changed in the step of p that changes the key.

Made == {i \in Installs : stamp[i] # 0}

Follows(p) ==
    CASE store' = store -> UNCHANGED heldVars
      [] store' = None ->
            /\ mark' = 0 /\ older' = {} /\ before' = {}
            /\ keeps' = FALSE
            /\ wanted' = wanted \ {store}
      [] store = None ->
            /\ mark' = IF Mode = "mark-used" THEN used ELSE stamp[p]
            /\ older' = seen[p] /\ before' = Made
            /\ UNCHANGED <<keeps, wanted>>
      [] OTHER ->
            /\ keeps' = (keeps /\ Mode # "keep-lost")
            /\ wanted' = IF store \in wanted THEN wanted \cup {store'} ELSE wanted
            /\ mark' = IF Mode = "mark-moved" THEN stamped ELSE mark
            /\ UNCHANGED <<older, before>>

\* p takes a stamp, newer than every one before it.
Stamps(p) ==
    /\ stamped' = stamped + 1
    /\ stamp' = [stamp EXCEPT ![p] = stamped + 1]

\* A rotation that found no key takes a stamp before it stores a fresh one.
Rotation(r) ==
    /\ IF pc[r] = "reissue" /\ stamp[r] = 0
       THEN Stamps(r) /\ UNCHANGED keyVars
       ELSE Rotate(r) /\ UNCHANGED <<stamped, stamp>>
    /\ Follows(r)
    /\ seen' = [seen EXCEPT ![r] =
        IF pc'[r] = "reissue" /\ pc[r] = "load" THEN Made ELSE IF pc'[r] = "done" THEN {} ELSE @]
    /\ UNCHANGED <<at, has, row, serverVars, given, left>>

Revocation(v) ==
    /\ Revoke(v)
    /\ Follows(v)
    /\ UNCHANGED <<at, has, stamped, stamp, row, serverVars, seen, given, left>>

----------------------------------------------------------------------------
\* An install, and the server's agent. What a run has read is forgotten as it ends.

Moves(p, step) == at' = [at EXCEPT ![p] = step]

Stops(p, step) == Moves(p, step) /\ has' = [has EXCEPT ![p] = None]

\* What no step of an install or the agent below changes.
Untouched == <<keyVars, stamped, stamp, mark, older, before, seen, given, left>>

MakeInstall(i) ==
    /\ at[i] = "stamp"
    /\ Stamps(i)
    /\ Moves(i, IF i \in Ssh THEN "load" ELSE "run")
    /\ UNCHANGED <<keyVars, has, heldVars, row, serverVars, seen, given, left>>

ILoad(i) ==
    /\ at[i] = "load"
    /\ has' = [has EXCEPT ![i] = store]
    /\ Moves(i, IF store = None THEN "done" ELSE "begin")
    /\ UNCHANGED <<Untouched, keeps, wanted, row, serverVars>>

\* One step in the store: written down only while the key it read is held, with the team's choice if it says one.
Begin(i) ==
    /\ at[i] = "begin"
    /\ IF store = has[i] \/ Mode = "begin-blind"
       THEN /\ row' = [row EXCEPT ![i] = "running"]
            /\ Moves(i, "facts") /\ UNCHANGED has
            /\ \E keep \in BOOLEAN :
                /\ keeps' = (keeps \/ keep)
                /\ wanted' = IF keep THEN wanted \cup {store} ELSE wanted
       ELSE Stops(i, "done") /\ UNCHANGED <<row, keeps, wanted>>
    /\ UNCHANGED <<Untouched, serverVars>>

SigningIn == {"facts", "install"}

\* It signs in to look at the server, then to run the script; refused, it has failed.
ISignIn(i) ==
    /\ at[i] \in SigningIn
    /\ IF has[i] \in lines
       THEN /\ IF at[i] = "facts" THEN Moves(i, "install") /\ UNCHANGED has ELSE Stops(i, "run")
            /\ UNCHANGED row
       ELSE Stops(i, "done") /\ row' = [row EXCEPT ![i] = "failed"]
    /\ UNCHANGED <<Untouched, keeps, wanted, serverVars>>

\* The script starts the agent anew, over SSH or by a person's hand.
RunScript(i) ==
    /\ at[i] = "run"
    /\ agent' = i
    /\ owns' = FALSE
    /\ Moves(i, IF i \in Ssh THEN "ran" ELSE "done")
    /\ UNCHANGED <<Untouched, has, keeps, wanted, row, used, sealed, called>>

\* It says how it ended: well only if the script came as far as the agent. Said late, it still counts.
IEnd(i) ==
    /\ at[i] \in {"run", "ran"}
    /\ \E how \in IF at[i] = "ran" THEN {"worked", "failed"} ELSE {"failed"} : row' = [row EXCEPT ![i] = how]
    /\ Moves(i, "done")
    /\ UNCHANGED <<Untouched, has, keeps, wanted, serverVars>>

\* Cut off, or its control plane stopped: it never says how it ended.
CutOff(i) ==
    /\ at[i] \in SigningIn \cup {"run", "ran"}
    /\ Stops(i, "done")
    /\ UNCHANGED <<Untouched, keeps, wanted, row, serverVars>>

\* It has not said how it ended for so long that it can no longer sign in: it counts as failed.
Overdue(i) ==
    /\ row[i] = "running"
    /\ at[i] \notin SigningIn \/ Mode = "overdue-early"
    /\ Mode # "never-overdue"
    /\ row' = [row EXCEPT ![i] = "failed"]
    /\ UNCHANGED <<Untouched, at, has, keeps, wanted, serverVars>>

SshInstall(i) == ILoad(i) \/ Begin(i) \/ ISignIn(i) \/ RunScript(i) \/ IEnd(i) \/ CutOff(i)

\* The agent's first call, with its install's key, answered with the server's own key. It is accepted for a newer
\* install than the last one accepted: an older one, though newer than `sealed`, is refused (decision 0181).
CallsWithInstallKey ==
    /\ agent # None /\ ~owns
    /\ stamp[agent] > used
    /\ used' = stamp[agent]
    /\ owns' = TRUE
    /\ UNCHANGED <<Untouched, at, has, keeps, wanted, row, sealed, agent, called>>

CallsWithOwnKey ==
    /\ owns
    /\ sealed' = used
    /\ called' = called \cup {agent}
    /\ UNCHANGED <<Untouched, at, has, keeps, wanted, row, used, agent, owns>>

----------------------------------------------------------------------------
\* Weft gives the key up.

Newest(i) == i \in Ssh /\ row[i] # "none" /\ \A j \in Ssh : row[j] # "none" => stamp[j] <= stamp[i]

Rule(from, whileRunning, afterFailed) ==
    /\ store # None /\ ~keeps
    /\ sealed > from
    /\ whileRunning \/ \A i \in Ssh : row[i] # "running"
    /\ \A i \in Ssh : Newest(i) =>
        IF row[i] = "worked" \/ afterFailed THEN sealed >= stamp[i] ELSE sealed > stamp[i]

Due == Rule(mark, FALSE, FALSE)

\* What the turn goes by: `Due`, unless Mode breaks it.
Looks == Rule(IF Mode = "no-mark" THEN 0 ELSE mark, Mode = "while-running", Mode = "after-failed")

\* Only Mode "two-steps" reads that a key is due in a step of its own.
ReadsDue(t) ==
    /\ Mode = "two-steps" /\ at[t] = "look" /\ Looks
    /\ has' = [has EXCEPT ![t] = store]
    /\ Moves(t, "forget")
    /\ UNCHANGED <<keyVars, given, left>>

GivesUp(t) ==
    /\ IF Mode = "two-steps" THEN at[t] = "forget" /\ store = has[t] ELSE at[t] = "look" /\ Looks
    /\ store' = None
    /\ has' = [has EXCEPT ![t] = store]
    /\ given' = given \cup {store}
    /\ Moves(t, "remove")
    /\ UNCHANGED <<lines, awaiting, pc, old, tries, left>>

\* It signs in once with the key it forgot. It may not come to it: the server is out of reach, or it was stopped.
TSignIn(t) ==
    /\ at[t] = "remove"
    /\ \/ /\ IF has[t] \in lines THEN Moves(t, "removing") /\ UNCHANGED has ELSE Stops(t, "look")
          /\ UNCHANGED left
       \/ Stops(t, "look") /\ left' = left \cup {has[t]}
    /\ UNCHANGED <<keyVars, given>>

TakesOff(t) ==
    /\ at[t] = "removing"
    /\ lines' = Removing(has[t], {})
    /\ Stops(t, "look")
    /\ UNCHANGED <<store, awaiting, pc, old, tries, given, left>>

Turn(t) ==
    /\ ReadsDue(t) \/ GivesUp(t) \/ TSignIn(t) \/ TakesOff(t)
    /\ Follows(t)
    /\ UNCHANGED <<stamped, stamp, row, serverVars, seen>>

----------------------------------------------------------------------------

GivingNext ==
    \/ \E r \in Rotations : Rotation(r)
    \/ \E v \in Revokes : Revocation(v)
    \/ OwnerAdds /\ UNCHANGED <<at, has, stamped, stamp, heldVars, row, serverVars, seen, given, left>>
    \/ \E i \in Installs : MakeInstall(i)
    \/ \E i \in Ssh : SshInstall(i) \/ Overdue(i)
    \/ \E i \in Scripts : RunScript(i)
    \/ CallsWithInstallKey \/ CallsWithOwnKey
    \/ \E t \in Turns : Turn(t)

\* A person need not install, nor run a script they made, and an agent need not call.
GivingSpec ==
    /\ GivingInit /\ [][GivingNext]_allVars
    /\ \A r \in Rotations : WF_allVars(Rotation(r))
    /\ \A v \in Revokes : WF_allVars(Revocation(v))
    /\ \A i \in Ssh : WF_allVars(SshInstall(i)) /\ WF_allVars(Overdue(i))
    /\ \A t \in Turns : WF_allVars(Turn(t))

\* No run is under way.
Settled ==
    /\ Done
    /\ \A i \in Ssh : at[i] \in {"stamp", "done"}
    /\ \A t \in Turns : at[t] = "look"

GivingTypes ==
    /\ TypeOK
    /\ has \in [Installs \cup Turns -> Keys \cup {None}]
    /\ stamp \in [Rotations \cup Installs -> 0..stamped]
    /\ mark \in 0..stamped /\ used \in 0..stamped /\ sealed \in 0..used
    /\ keeps \in BOOLEAN /\ owns \in BOOLEAN
    /\ row \in [Ssh -> {"none", "running", "worked", "failed"}]
    /\ agent \in Installs \cup {None}
    /\ older \subseteq before /\ before \subseteq Made /\ called \subseteq Made
    /\ left \subseteq given /\ given \subseteq Keys /\ wanted \subseteq Keys

\* `Tidy` beside the turns: while no run is under way, the server honours no key of Weft's but the one it holds, and
\* one it gave up when it could not reach the server or was stopped.
TidyBeside == Settled => lines \cap Keys \subseteq {store} \cup left

\* Weft itself never gives up a key an install over SSH has still to sign in with.
InstallKeepsItsKey == \A i \in Ssh : at[i] \in SigningIn => has[i] \notin given

\* Nor one the team said to keep.
KeptStays == [][given' # given => store \notin wanted]_allVars

\* Nor one made after a revocation, until the agent of an install made after that revocation has called.
NewKeyWaits == [][given' # given => called \ older # {}]_allVars

\* Nor one while the newest install over SSH is unproven, and no newer install is proven.
ProvenFirst ==
    [][given' # given => \A i \in Ssh : Newest(i) =>
        \/ row[i] = "worked" /\ i \in called
        \/ \E j \in called : stamp[j] > stamp[i]]_allVars

\* Every run ends.
AllEnd == <>[]Settled

\* A key that goes on being due is forgotten.
DueGoes == []<>~Due

\* The rule shuts out no ordinary install: made after the key was stored and the newest there is, worked if it was
\* over SSH, its agent called with the server's own key, and nobody said to keep the key. The key does not stay.
Ordinary(i) ==
    /\ store # None /\ store \notin wanted
    /\ i \in called \ before
    /\ i \in Ssh => row[i] = "worked"
    /\ \A j \in Installs : stamp[j] <= stamp[i]
OrdinaryGoes == \A i \in Installs : []<>~Ordinary(i)

=============================================================================
