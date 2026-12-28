# `ServerLifecycle.tla`

## What it models

A server Weft makes in a team's cloud account (what must hold of it is in `ServerLifecycleClaims.tla`), from the
reservation under the account's limit to the machine's removal (decision 0038): two control planes reading the account's
token, reserving, asking the provider (whose answer may be lost), recording the machine and crashing between any two
steps; first boots that call in or never do; placement, draining, retiring, the boot deadline's tombstone, destroying, a
person removing a server whatever phase it is in, a person connecting another account in the account's place, in two
steps (the servers kept are read and checked, then the account is kept), one connect at a time, and the account's owner
deleting a machine at the provider; every pass listing the provider to settle lost answers. The phases it moves through
equal `crates/domain/src/server_phase.rs`'s table (a conformance test)

## What was checked

**Yes**, every CI run that touches a spec: every state of `ServerLifecycleMC` (80,544 of them: one team, two servers,
two control planes, a limit of one, one crash), of `ServerLifecycleTeamsMC` (59,200: two teams with a server each,
passes for either team, and no account connected in the place of another, which touches one team alone) and of
`ServerLifecycleAccountsMC` (7,308: a team's second account, in every mode the two may be set to), with liveness.
Thirteen naive versions must break, one of them in two ways: one that frees the reservation when the answer is lost, one
with no boot deadline, one that gives up on a silent server without the tombstone, one that never lists the provider,
one that forgets a quiet server in no list with an app placed on it, one that keeps its place for ever once it is
retired, one whose pass for one team settles and destroys another's servers, one that looks only at the account it adds
servers in, one that gives up on servers in a dry run, one that connects another account while a create is on its way,
one that reserves a place with the token of an account replaced since, one that connects another account over a place
reserved since it was checked, and one where a person's removal destroys at once, with no tombstone and no settling,
which loses an app just placed and forgets a machine that runs

## What `ServerLifecycle` claims

- `NeverOverMax`: no team pays for more machines than the limit it set on its account. A reservation is kept
  until the provider says no or a listing shows no machine; `must-fail-forget` frees it when the answer is lost,
  and a second machine is made beside one that was made after all.
- `NoneForgottenRunning`: the control plane never forgets a machine that is still running, whoever asks for its removal:
  `must-fail-byhand-forgets` is a person removing a reservation whose answer was lost, its machine asked for by an empty
  id, "not found", and forgotten. Each team has an
  account of its own, and the autoscaler's pass for a team lists that account and acts with its token on that
  team's servers alone (`ServerLifecycleTeamsMC`: two teams, two control planes whose passes are for either).
  `must-fail-crossteam` settles and destroys every team's servers against the one account its pass lists: the
  other team's reservation, whose machine runs in its own account, is freed as "not found", and its machine is
  "removed" from an account it was never in, then forgotten while still billed.
  Another account is connected in an account's place only once no create can still make a machine there.
  `must-fail-connects` takes a reservation that neither account shows for one never made: the machine is made after it,
  the new account does not show it, and its reservation is freed (#1703). The token a server is made with is read a step
  before its place is reserved, and the servers a connect checks a step before the account is kept, so each of the two
  writes compares what was read (#1721). `must-fail-stale` reserves a place whichever account is connected by then, and
  the machine is made in the one that was replaced. `must-fail-unchecked` keeps the account though a place was reserved
  in the one before it since the check. In the code these are `CloudStore::reserve` and `CloudStore::connect_checked`,
  held to it by the store's contract and, both at once, by a test on Postgres. A person who leaves the servers behind on
  purpose (`leave_servers`) is not in the model: they are told that what still runs there is billed.
- `NoAppLost`: a machine is only removed with no app on it. A server that never called in is given up on with a
  tombstone written only where no record exists; `must-fail-unfenced` destroys it from what it read, after its
  agent called in and took an app.
- `NoneForgottenInUse`: a server is forgotten only with no app placed on it and, where its agent called in, once it
  is retired, so that nothing is placed on it later. `must-fail-quiet` is a server whose creation went unanswered,
  whose agent called in and took an app, and whose machine was then deleted at the provider: a person's removal found
  it in no list and forgot it, its app still placed there.
- `EveryPlaceGivenBack`: a retired server is destroyed, if its machine still runs, and gives up its place under the limit
  in the end, whichever of its team's accounts it is in and whatever that account's mode. `must-fail-kept` keeps that same
  server for its record, and its place is held for ever; `must-fail-oneaccount` looks only at the account it adds servers
  in, and what was retired in another is billed for ever.
- `PhasesFollowTheTable`: every server moves only along `Transitions`, which `server_phase.rs` mirrors.
- `EveryMachineManaged`: every running machine ends up recorded or removed, never billed unseen;
  `must-fail-noreconcile` never lists the provider, and a crash after the create leaves one nobody manages.
- `NoDeadServerForever`: a machine whose first boot never calls in is removed in the end where its account's mode is
  on, and stops holding the autoscaler in "a server is booting"; `must-fail-nodeadline` has no deadline.
- `OnlyPeopleGiveUp`: no pass gives up on a server in an account in a dry run or whose scaling is off;
  `must-fail-anymode` does.
