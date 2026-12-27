# `CallKey.tla`

## What it models

A server's call key (decision 0181): an agent that signs every call with a key pair of its own, a store that binds one
public key per server, installs made one after another with a new pair or the old one kept, answers lost, requests from
before an install served after it, a server installed before call keys whose agent takes a release that signs, and a
thief holding every install key made and the server's own key, never the agent's private key

## What was checked

**Yes**, every CI run that touches a spec: every state of `CallKeyMC` (28,012 of them: three installs, two lost answers,
a fresh install and one from before call keys, a thief), with liveness. Four shortcuts must break: binding whichever key
presents an install key last (a copy presented after the agent got in takes the server over), admitting the own key
unsigned once a key is bound (a copy of the kept key opens the server for ever), refusing an install key once sealed
even signed with its bound key (installed again with the key kept, a lost answer locks the agent out), and never binding
a new key once one is bound (installed again with a new key, the agent is refused)

## What `CallKey` claims

- `NoThiefOnceIn`: once the agent has been admitted with its own pair bound, nobody without its private key is admitted
  until the server is installed again: not with a copy of any install key, nor with the server's own key, signed with
  another key or not signed at all.
- `NoLockoutWithoutThief`: the agent is never refused unless someone else got in first: not for a lost answer, a
  request from before an install served after it, or an install that keeps its pair or makes a new one.
- `GetsIn`: unless someone else gets in, the agent ends up calling with the server's own key, signed with its pair,
  which is the one bound, and every install key it was given is sealed.

The store keeps decision 0180's stamps and, beside them, the pair bound and the install it was bound for. An install
key binds the pair its call is signed with when its install is newer than the one bound and newer than any the own key
has been used since; the same install's key with the same pair is answered again, sealed or not; anything else is
refused. The own key is admitted with no pair bound, binding the pair it is signed with if it is signed, and with one
bound only signed with it; admitted, it seals as in decision 0180. The thief's tries are served as they are made: one
served later is the same as one made later, since nothing it holds is ever taken away. `CallKeyMC.must-fail-last.cfg`
binds whichever pair presents the install key last: the thief's copy, presented after the agent got in, takes the
server over. `CallKeyMC.must-fail-bearer.cfg` admits the own key unsigned once a pair is bound: a copy of the kept key
file opens the server. `CallKeyMC.must-fail-spent.cfg` refuses an install key once sealed even signed with its bound
pair, decision 0180's rule alone: installed again with the pair kept, the old agent's request seals the new install,
and a lost answer locks the new agent out. `CallKeyMC.must-fail-keep.cfg` never binds a new pair once one is bound:
installed again with a new pair, the agent is refused. Not modelled: the signature's text and its five minutes (a
request is signed or not, with one pair or another), and the server being retired, which refuses every key.
