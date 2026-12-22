# 0181: Each server signs its calls with a key pair of its own

Date: 2026-12-11. Status: accepted. Adds to decisions 0003 (agents call over HTTPS), 0041 (each server's own key) and
0180 (install keys): the mTLS the PRD names for the agent's connection, as signatures the control plane checks.

## Question

The PRD's agent gateway is "mTLS over WebSocket", and "routine work flows over the agent's outbound mTLS connection".
Decision 0003 chose HTTPS calls, which carry the same typed messages a WebSocket would. What mTLS adds is the agent
proving, on every connection, that it holds a private key that never leaves its server. Weft's agents prove nothing of
the kind: every call carries a bearer key, the server's own (`wsa1.`), kept in the agent's data folder since decision
0180. Whoever reads it acts as the server until the server is removed: a backup of the folder, a log line, a proxy that
ends TLS in front of the control plane, a self-hosted control plane spoken to over plain HTTP (threat model, gap 10).
And whoever holds the control plane's secret key can make any server's key. How does an agent prove it holds a key of
its own, and what does the control plane do with that?

## Decision

- **Each agent makes a key pair once, in its data folder** (`call-key`, readable by the agent's user alone): an
  Ed25519 key derived for `weft agent call v1` from 32 random bytes, as the server's identity and router keys are
  (`crates/adapters/crypto/src/call_key.rs`). An install removes it with the kept server key, so a server installed
  again gets a new pair.
- **Every call is signed with it.** The signed text (`weft_domain::call_key::Call::message`) is `weft agent call v1`,
  the method, the path and query, the time in milliseconds, the SHA-256 of the body and the `Authorization` header, a
  line each. The call carries its public key in `x-weft-call-key` (`ed25519:<hex>`) and the time and signature in
  `x-weft-call-signature` (`<milliseconds>.<base64url>`).
- **The control plane binds one public key to each server**, in the store that keeps its install stamps, and from then
  on admits a call with the server's own key or an install key only when it is signed with that key, at a time within
  five minutes of the control plane's clock. A call with no signature, signed with another key, or signed too long ago
  or too far ahead, is refused with 401 and says which. The body is read whole before the call is checked, up to the
  2 MiB a JSON body may be.
- **What binds a key:**
  - An install key binds the key its first call is signed with, for that install. A newer install's key binds afresh.
    The same install's key, signed with the same key, is answered again: an answer that was lost, or the agent's loops
    calling at once as it starts. Signed with another key, it is refused, and the control plane logs that someone else
    called first with a copy of the install: install the server again. An install key is never accepted unsigned.
  - A server installed before call keys has none bound. Its own key binds the first key a call with it is signed with,
    and works unsigned until then, so a server keeps calling through the release that brings call keys and binds at
    its first call from it.
  - An install key signed with the key bound for its install is answered even after the server's own key has been
    used (decision 0180 would refuse it). Only the agent of that install holds that private key, so it is answered,
    and the corner case decision 0180 allowed, an old agent's request sealing a new install whose answer was lost, no
    longer locks anyone out.
- **The agent learns the control plane's clock** from each answer's `Date` header, and signs with that time when its
  own clock is more than a minute out, so a server whose clock is wrong is never refused for it. The minutes and log
  lines it sends are dated by it too (decision 0054).
- **Modelled first** (`specs/tla/CallKey.tla`): installs made one after another with a new pair or the old one kept,
  answers lost, requests from before an install served after it, a server installed before call keys whose agent takes
  a release that signs, and a thief holding every install key made and the server's own key, but not the agent's
  private key. `NoThiefOnceIn`, `NoLockoutWithoutThief` and `GetsIn` hold. Each of these breaks one:
  - binding whichever key presents the install key last;
  - admitting the own key unsigned once a key is bound;
  - refusing an install key once sealed, even signed with its bound key;
  - never binding a new key once one is bound.

## Why signatures, not TLS client certificates

- The control plane speaks plain HTTP and is reached through whatever ends TLS in front of it: a self-hoster's proxy
  (`docs/self-hosting.md`: "until it is put behind HTTPS"), a host's load balancer. A client certificate ends there,
  unless every such proxy is set to ask for one and pass it on in a header the control plane would then have to
  trust. A signature travels inside the request through all of them and is checked by the control plane itself.
- It proves what the handshake of mTLS proves, that the caller holds the private key now, and more: it is bound to the
  one request. Replayed, it is good only for the same method, path, body and key, and only for five minutes.
- The control plane's half of mTLS is the certificate the agent already checks over HTTPS. A WebSocket stays as
  decision 0003 left it.

## Consequences

- The kept server key, a copy of an install's files, or a key read from a log or a proxy opens nothing on a server
  whose key is bound: a call also needs the private key, which never leaves the server. Nor does the control plane's
  secret key: it signs server keys, not call keys.
- A request read on the wire (plain HTTP to a self-hosted control plane) can be sent again for five minutes, as it is;
  no other request can be made from it. The control plane keeps no record of the signatures it has seen, so the same
  call sent again within that time does again what it did; every agent call is a claim, a renewal under a lease, or a
  report or state that may be sent twice.
- An agent that cannot sign is refused on a server whose key is bound. No release before this one exists (the first,
  0.1.0, holds this), so every release an agent goes back to signs. An agent built before this change, going back to
  that build after its server bound a key, is refused until the server is installed again.
- A server that loses its data folder must be installed again: the private key is gone, as the kept server key
  already was.
- The private key is a file the agent's user can read, as mTLS's would be: whoever can read files as that user acts as
  the server, until it is installed again or removed.
- Changing a server's pair alone, without an install, is not possible (threat model, gap 2).
- The operator's `WEFT_AGENT_TOKEN`, for an agent started by hand, stays a bearer token: it is the operator's own.
- Each call costs a SHA-256 of its body and one Ed25519 check, and reads the bound key in the statement every call
  already made to the store; a server installed before call keys writes once, when it binds.
