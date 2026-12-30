# `ServicePorts.tla`

## What it models

The port a service keeps on its server's loopback, and the file that names it for the router (issue #2092, decision 2051;
`bins/agent/src/services/ports.rs`, `claims.rs`, `reconciling.rs`): the service's own thread choosing the port, starting
the service, saying that it listens and that it ended, and removing it; the house-keeping listing what runs, and a step
later taking out of the file what an earlier agent named and no longer runs; an app given a port; another program taking
one; and the agent restarting, all at any moment.

## What was checked

**Yes**, every CI run that touches a spec: every state of `ServicePortsMC` (1,026 of them: one service, one app, another
program and three ports, each act as often as it likes). Five naive versions must break.

## What `ServicePorts` claims

- `NoPortTwice`: no app has a service's port, also while the service is stopped. `-stopped` keeps an app from it only while
  the service runs.
- `HasOne`, `RunsOnItsOwn`, `RunsAlone`: a service that is started has a port, runs on that one, and nothing else is there.
- `StaysPut`: it gets another only when another program has its own and it does not run. `-busy` does not look whether it
  is the service itself that has it: one that an earlier agent left running gets a port it does not listen on.
- `NamesItsOwn`, `OnlyRunningIsNamed`: the file names no port but the service's own, and only once it runs there. `-leaves`
  gives it another while the file names the old one, which is another program's now.
- `SaidIsNamed`, `StaysNamed`: one that was said to listen stays in the file until its thread says that it ended, and one
  an earlier agent named for as long as it runs. `-trusts` takes out whatever is not in the house-keeping's list, also a
  service that began to listen after the list was made.
- `EndedGoes`: one that ended leaves the file, also when nobody tells this agent of it. `-once` looks a single time at what
  the earlier agent named: a service that ends after that stays in the file for good.

Reading every port in use and choosing one is one step here, as in `AppTurns.tla`: in the code it is under the claims' lock.
Taken as given: that a port is on disk before it counts, and that some agent lives long enough to act on what it listed.

Not modelled: a runtime that cannot say what runs, for which nothing is done; a second service, which is to the first what
the app is; an app's port held by a frozen one (`AppTurns.tla`); and the router, which reads the file a moment after it is
written: a removed service's port may be given to an app while the router still has the old file, and what keeps it from
sending anything there is its table, which names no link to that service any more (#2069). So it is at a
service's own address: `another_program_with_the_port_of_a_service_that_went_meanwhile_is_sent_nothing` in
`bins/router/src/service_hosts_tests.rs`.
