# `FirstCall.tla`

## What it models

A server's first call, which is the event `server_connected` (decision 0028; `ServerStore::called`, `heartbeat` in
`bins/control-plane/src/http/agent.rs`): calls that name one server, of its team and of another, under way at once at
any number of control planes, each writing the server's record or turned away, and sending the event if its write was
the first; a stop before the send, a send that fails, and a server buried before it ever called

## What was checked

**Yes**, every CI run that touches a spec: every state of `FirstCallMC` (three calls of one team, two of another), with
liveness. Two naive versions must break: looking for the record and writing it in two steps, and sending before it is
known whose the server is

## What `FirstCall` claims

- `OnceAServer`: however many calls arrive at once, one at most says that the server connected.
- `OnlyItsTeams`: it is said for the team the server is, never by a call that was turned away.
- `AnotherTeamsWritesNothing`, `StaysItsTeams`: a call that names another team's server writes nothing, and a server that
  has a team stays that team's.
- `SaidInTheEnd`: every call is answered, and a server that called is said to have connected, unless the event was lost or
  its team had buried it before.

`FirstCallMC.must-fail-twosteps.cfg` is the heartbeat until #1062: it looked for the server among its team's and then wrote,
so two first calls that both found none both said so. One statement that asks what was there as it began is the same: the
store answers from the write itself. `FirstCallMC.must-fail-unasked.cfg` says so before it is known whose the server is.

Taken as given: a server's record is never deleted, only retired. The server store's contract holds both stores to it, and
`a_call_that_waited_for_the_first_ones_write_is_not_the_first_too` holds a first write open while another call waits for it.
