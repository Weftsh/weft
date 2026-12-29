# `CallerPorts.tla`

## What it models

How the router knows which app calls a peer in a private network (decision 0167; `bins/agent/src/caller_ports.rs`,
`bins/router/src/callers.rs`): the agent giving each app a port on the server's loopback in the file the router reads,
the app's forwarder sending its calls there, the router reading the file and applying it a step later and writing back
what it listens on for whom, apps stopping (frozen or replaced) and starting again on the same port, and a port taken
back once its app is gone and given to another

## What was checked

**Yes**, every CI run that touches a spec: every state of `CallerPortsMC` (120 of them: two apps and one port, so it
always changes hands), with every app given a port running in the end. Two naive agents must break: one that takes a
port back while the app's forwarder still sends to it, and one that starts the forwarder before the router has said it
listens on the port for that app

## What `CallerPorts` claims

- `NeverTakenForAnother`: every call the router takes on a caller port is the call of the app the port was given to, so
  a private network's peer is never told one app called when another did.
- `GivenAPortRuns`: an app given a port runs in the end: the router reads the file, listens on its port for it and says
  so.

The agent starts an app's forwarder only once the router has written back that it listens on the app's port for that
app, and takes a port back only once the app's forwarder has stopped; a frozen app keeps its port. The router applies a
file it read a step earlier, so its listeners can lag the file: an app waiting for the router's word never sends while
the router still takes its port for the app that had it. `CallerPortsMC.must-fail-early.cfg` takes a port back while the
app's forwarder still runs: the next app given it has the router take the first app's calls for its own.
`CallerPortsMC.must-fail-eager.cfg` starts the forwarder without waiting: the router applies a file it read before the
port changed hands, and takes the new app's calls for the old one's. Checked as well, not kept as a configuration: three
apps and two ports (14,066 states), with the same answer.

The port an app reaches one of its services on (decision 2051) is listed, held and said in the same files, so all this
holds of it with "app" read as one revision and one service. `callers_tests.rs` in `bins/router/src` holds the router
to it: `a_port_listed_anew_for_another_service_or_revision_is_from_then_on_that_ones_alone`. The agent
(`bins/agent/src/service_ports.rs`) is held to it by
`a_port_is_given_only_once_the_router_listens_on_it_for_exactly_that_revision_and_service`, which is `eager`, and
`an_unlinked_apps_port_is_taken_back_once_nothing_of_its_revision_runs_or_starts`, which is `early`. A port that another
program took first is given up for another only while nothing of the revision runs, for the same reason:
`a_port_something_else_has_is_given_up_for_another_only_while_nothing_of_the_revision_runs`.
