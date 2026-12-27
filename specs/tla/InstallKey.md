# `InstallKey.tla`

## What it models

A server's install key (decision 0180): installs made one after another, each with a key stamped when it was made, an
agent that calls with its install's key until it is handed the server's own key, answers lost, requests from before an
install served after it, and a thief holding a copy of every install key (a cloud's user data, an install's file)

## What was checked

**Yes**, every CI run that touches a spec: every state of `InstallKeyMC` (22,384 of them: two installs, one lost answer,
a thief), with liveness. Three shortcuts must break: spending an install key the moment it is accepted (a lost answer
locks the agent out), sealing up to the newest install made rather than the newest used (a request from before an
install locks out the next), and letting the own key seal nothing (a key read from the install opens the server for
ever)

## What `InstallKey` claims

- `DeadOnceOwnUsed`: once the agent has called with the server's own key after an install, no install key from that
  install or before is accepted again: whoever reads the install afterwards holds a key that opens nothing.
- `NoLockoutWithoutThief`: the agent is never refused its install key unless someone else got in with a copy first, or
  the corner case below happened.
- `GetsIn`: unless someone else gets in with a copy, or the corner case happens, the agent ends up calling with its own
  key and its install key is sealed.

The store keeps two stamps per server: `used`, the newest install key it accepted, and `sealed`, the newest of those
the own key has been used since. An install key is accepted while it is newer than `sealed`, and is answered with the
own key; a call with the own key moves `sealed` up to `used`, never further. So an answer lost on its way leaves the
install key working until the agent has the own key and uses it, and a request the old agent sent before the server
was installed again seals only what was already in use. `InstallKeyMC.must-fail.cfg` spends an install key the moment
it is accepted: a lost answer leaves the agent with a key that no longer works. `InstallKeyMC.must-fail-now.cfg` seals
up to the newest install made: the old agent's request, served after the server was installed again, seals the new
install's key before its agent has used it. `InstallKeyMC.must-fail-never.cfg` lets the own key seal nothing: a key
read from the install later is still accepted. The corner case, which installing again undoes: the server is installed
again while its old agent's request with the own key is on its way, the new agent's install key is accepted, the old
request is served after it, and the answer to the new agent is lost. Not modelled: the signature on each key (a key
nobody signed is refused before the store is asked), and the server being retired, which refuses every key.
