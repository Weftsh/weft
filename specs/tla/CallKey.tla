-------------------------------- MODULE CallKey --------------------------------
(***************************************************************************)
(* A server's call key (decision 0181; crates/domain/src/call_key.rs)      *)
(*                                                                         *)
(* Each agent makes a key pair in its data folder and signs every call     *)
(* with it. The store binds one public key per server, and from then on    *)
(* admits only calls signed with it, whatever bearer key they carry. An    *)
(* install key (decision 0180) binds the key it is first presented with,   *)
(* for its install: a newer install's key binds afresh, the same install's *)
(* key with the same pair is answered again, and with another pair it is   *)
(* refused. A server installed before call keys has none bound: its own    *)
(* key binds the first pair it is signed with, and is admitted unsigned    *)
(* until then.                                                             *)
(*                                                                         *)
(* The thief holds a copy of every install key made and of the server's    *)
(* own key (a backup of the kept file, a log), never the agent's private   *)
(* key. Answers can be lost; an install made again restarts the agent with *)
(* a new install key and a new pair, or with the pair it had (an install   *)
(* that leaves the key file), while the old agent's requests may still be  *)
(* served. A server installed before call keys starts with its agent on    *)
(* the own key, unsigned, until it takes a release that signs.             *)
(*                                                                         *)
(* Mode "correct" is the design. "last" binds whichever pair presents the  *)
(* install key last; "bearer" admits the own key unsigned once a pair is   *)
(* bound; "spent" refuses an install key once sealed even with its bound   *)
(* pair (decision 0180's rule alone); "keep" never binds a new pair once   *)
(* one is bound.                                                           *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Installs,   \* how many times the server is installed
    Losses,     \* how many answers may be lost
    Mode

Own == 0                    \* the key a request carries: 0 the own key, else an install key's stamp
None == 0                   \* no pair: an unsigned request, an agent with no key yet, or no key bound
Thief == Installs + 1       \* the thief's pair; the agent's are 1..Installs, named for the install that made them
Pairs == 0..Thief
Stamps == 0..Installs

VARIABLES
    latest,     \* the stamp of the newest install made
    holds,      \* the key the agent calls with: Own, or the stamp of its install key
    pair,       \* the agent's key pair (None before an agent installed before call keys takes a release that signs)
    handing,    \* an answer handing the own key is on its way to the agent
    requests,   \* the agent's requests on their way: [from, key, sig, after] (after: the install it was on)
    used,       \* the store: the newest install key it has accepted
    sealed,     \* the store: the newest install key the own key has been used since
    bound,      \* the store: the pair calls must be signed with (None: none bound)
    boundFor,   \* the store: the install stamp it was bound for
    thiefIn,    \* a request of the thief's has been admitted
    agentIn,    \* the newest install the agent was admitted on with its own pair bound (0: none)
    lost,       \* answers lost so far
    breach      \* a request of the thief's was admitted while the agent was in on the newest install

vars == <<latest, holds, pair, handing, requests, used, sealed, bound, boundFor, thiefIn, agentIn, lost, breach>>

Max(a, b) == IF a >= b THEN a ELSE b

\* A fresh install, or a server installed before call keys: its install key traded and sealed long ago, its agent on
\* the own key with no pair, nothing bound.
Init ==
    /\ \E legacy \in BOOLEAN :
        /\ holds = IF legacy THEN Own ELSE 1
        /\ pair = IF legacy THEN None ELSE 1
        /\ used = IF legacy THEN 1 ELSE 0
        /\ sealed = used
    /\ latest = 1
    /\ handing = FALSE
    /\ requests = {}
    /\ bound = None
    /\ boundFor = 0
    /\ thiefIn = FALSE
    /\ agentIn = 0
    /\ lost = 0
    /\ breach = FALSE

\* Installed again: the agent restarts with the new install's key, and a new pair or the one it kept.
Install ==
    /\ latest < Installs
    /\ latest' = latest + 1
    /\ holds' = latest + 1
    /\ pair' \in IF pair = None THEN {latest + 1} ELSE {pair, latest + 1}
    /\ handing' = FALSE
    /\ UNCHANGED <<requests, used, sealed, bound, boundFor, thiefIn, agentIn, lost, breach>>

\* An agent installed before call keys takes a release that signs, and makes its pair.
Upgrade ==
    /\ pair = None
    /\ pair' = latest
    /\ UNCHANGED <<latest, holds, handing, requests, used, sealed, bound, boundFor, thiefIn, agentIn, lost, breach>>

AgentCalls ==
    /\ requests' = requests \cup {[from |-> "agent", key |-> holds, sig |-> pair, after |-> latest]}
    /\ UNCHANGED <<latest, holds, pair, handing, used, sealed, bound, boundFor, thiefIn, agentIn, lost, breach>>

\* Whether an install key `k` signed with pair `s` is accepted, and whether it binds `s`.
InstallOK(k, s) ==
    /\ s # None
    /\ CASE Mode = "last" -> sealed < k /\ boundFor <= k
         [] Mode = "spent" -> sealed < k /\ (boundFor < k \/ (boundFor = k /\ bound = s))
         [] Mode = "keep" -> sealed < k /\ (bound = None \/ bound = s)
         [] OTHER -> (boundFor < k /\ sealed < k) \/ (boundFor = k /\ bound = s)

Binds(k) == IF Mode = "keep" THEN bound = None ELSE (boundFor < k \/ Mode = "last")

\* Whether the own key signed with pair `s` (None: unsigned) is admitted.
OwnOK(s) ==
    \/ bound = None
    \/ bound = s
    \/ Mode = "bearer" /\ s = None

\* What follows from admitting request `r`, with `b` the pair bound once it is served.
Admitted(r, b) ==
    /\ thiefIn' = (thiefIn \/ r.from = "thief")
    /\ agentIn' = IF r.from = "agent" /\ r.after = latest /\ r.sig # None /\ b = r.sig THEN latest ELSE agentIn
    /\ breach' = (breach \/ (r.from = "thief" /\ agentIn = latest))

ServeInstall(r) ==
    /\ r.key # Own
    /\ IF InstallOK(r.key, r.sig)
       THEN /\ bound' = IF Binds(r.key) THEN r.sig ELSE bound
            /\ boundFor' = IF Binds(r.key) THEN r.key ELSE boundFor
            /\ used' = Max(used, r.key)
            \* The answer reaches an agent still on that install, or is lost with the process that sent it.
            /\ handing' = (handing \/ (r.from = "agent" /\ r.after = latest))
            /\ Admitted(r, bound')
       ELSE UNCHANGED <<bound, boundFor, used, handing, thiefIn, agentIn, breach>>
    /\ UNCHANGED <<latest, holds, pair, sealed, lost>>

\* The own key served: admitted as the pair bound allows, binding the first pair it is signed with, and it seals.
ServeOwn(r) ==
    /\ r.key = Own
    /\ IF OwnOK(r.sig)
       THEN /\ bound' = IF bound = None THEN r.sig ELSE bound
            /\ boundFor' = IF bound = None /\ r.sig # None THEN used ELSE boundFor
            /\ sealed' = Max(sealed, used)
            /\ Admitted(r, bound')
       ELSE UNCHANGED <<bound, boundFor, sealed, thiefIn, agentIn, breach>>
    /\ UNCHANGED <<latest, holds, pair, handing, used, lost>>

Serve(r) == ServeInstall(r) \/ ServeOwn(r)

\* A request of the agent's, served once, whenever it arrives.
ServeAgent(r) ==
    /\ r \in requests
    /\ requests' = requests \ {r}
    /\ Serve(r)

\* The thief tries any install key made so far, signed with its own pair, or the own key, signed or not. Its tries are
\* served as they are made: one served later is the same as one made later, as nothing it holds is ever taken away.
ThiefTry(k, s) ==
    /\ k \in 0..latest
    /\ s \in IF k = Own THEN {None, Thief} ELSE {Thief}
    /\ requests' = requests
    /\ Serve([from |-> "thief", key |-> k, sig |-> s, after |-> latest])

Deliver ==
    /\ handing
    /\ handing' = FALSE
    /\ holds' = Own
    /\ UNCHANGED <<latest, pair, requests, used, sealed, bound, boundFor, thiefIn, agentIn, lost, breach>>

Lose ==
    /\ handing
    /\ lost < Losses
    /\ handing' = FALSE
    /\ lost' = lost + 1
    /\ UNCHANGED <<latest, holds, pair, requests, used, sealed, bound, boundFor, thiefIn, agentIn, breach>>

Next ==
    \/ Install
    \/ Upgrade
    \/ AgentCalls
    \/ \E k \in Stamps, s \in Pairs : ThiefTry(k, s)
    \/ \E r \in requests : ServeAgent(r)
    \/ Deliver
    \/ Lose

Requests == [from : {"agent"}, key : Stamps, sig : Pairs, after : 1..Installs]

Spec == Init /\ [][Next]_vars
    /\ WF_vars(Upgrade)
    /\ WF_vars(AgentCalls)
    /\ WF_vars(Deliver)
    /\ \A r \in Requests : WF_vars(ServeAgent(r))

TypeOK ==
    /\ latest \in 1..Installs
    /\ holds \in Stamps
    /\ pair \in 0..Installs
    /\ handing \in BOOLEAN
    /\ requests \subseteq Requests
    /\ used \in Stamps /\ sealed \in Stamps
    /\ bound \in Pairs /\ boundFor \in Stamps
    /\ thiefIn \in BOOLEAN
    /\ agentIn \in Stamps
    /\ lost \in 0..Losses
    /\ breach \in BOOLEAN

\* Once the agent has been admitted with its own pair bound, nobody without its private key is admitted until the
\* server is installed again: not with a copy of any install key, nor with the server's own key, signed or not.
NoThiefOnceIn == ~breach

\* The agent is never refused unless someone else got in first: not for a lost answer, a request from before an
\* install served after it, an install that keeps its pair or one that makes a new one.
AgentOK ==
    IF holds = Own THEN OwnOK(pair) ELSE InstallOK(holds, pair)

NoLockoutWithoutThief == (~handing /\ ~AgentOK) => thiefIn

\* Unless someone else gets in, the agent ends up calling with the server's own key, signed with its pair, which is
\* the one bound, and every install key it was given sealed.
GetsIn == [](~thiefIn) => <>[](holds = Own /\ pair # None /\ bound = pair /\ sealed = used)
=============================================================================
