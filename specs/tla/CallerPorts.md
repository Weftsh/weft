# `CallerPorts.tla`

## What it models

How the router knows which app calls a peer in a private network (decision 0167; `bins/agent/src/caller_ports.rs`,
`bins/router/src/callers.rs`): the agent giving each app a port on the server's loopback in the file the router reads,
the app's forwarder sending its calls there, the router reading the file and applying it a step later and writing back
what it listens on for whom, apps stopping (frozen or replaced) and starting again on the same port, and a port taken
back once its app is gone and given to another.

Commands too (`bins/agent/src/command_services.rs`): a release command, a one-off command or a cron's is counted as its
revision's from before it asks for the port until its own forwarder has ended. It may be the revision's first, with no app
of it ever started; it may fail as it waits, or give up a port that another program has

## What was checked

**Yes**, every CI run that touches a spec: every state of `CallerPortsMC` (958 of them: two apps, two commands and one
port, so it always changes hands), with every app given a port running in the end. Seven naive agents must break: one that
takes a port back while the app's forwarder still sends to it, one that does while a command's does, one that starts an
app's forwarder before the router has said it listens on the port for that app, one that starts a command's so, one whose
command gives up a port another command of the revision sends to, and two that give a port again too soon

## What `CallerPorts` claims

- `NeverTakenForAnother`: every call the router takes on a caller port is the call of the app the port was given to, so
  a private network's peer is never told one app called when another did.
- `KeepsItsPort`: a command has the port it was started with until it ends, whatever else of its revision ends meanwhile.
- `ACommandsWaitEnds`: a command whose revision has a port does not wait on it for ever.
- `GivenAPortRuns`: an app given a port runs in the end: the router reads the file, listens on its port for it and says
  so.

The agent starts an app's forwarder only once the router has written back that it listens on the app's port for that
app, and takes a port back only once the app's forwarder has stopped; a frozen app keeps its port. The router applies a
file it read a step earlier, so its listeners can lag the file: an app waiting for the router's word never sends while
the router still takes its port for the app that had it. `CallerPortsMC.must-fail-early.cfg` takes a port back while the
app's forwarder still runs: the next app given it has the router take the first app's calls for its own.
`CallerPortsMC.must-fail-eager.cfg` starts the forwarder without waiting: the router applies a file it read before the
port changed hands, and takes the new app's calls for the old one's. Checked as well, not kept as a configuration: two
ports in place of one (20,206 states), with the same answer.

With commands a port can be taken back from a revision nothing of which ever ran, while the router still has to apply its
read of it. Given at once to the app that had it before, that app would start on the router's old word for it, and the
router would then take its calls for the other's (`must-fail-told`); so it would on a port the router listens on and has
not said so yet (`must-fail-bound`). `Callers::pick` gives neither: none the router says it holds, and none that
something listens on.

The port an app reaches one of its services on (decision 2051) is listed, held and said in the same files, so all this
holds of it with "app" read as one revision and one service. `callers_tests.rs` in `bins/router/src` holds the router
to it: `a_port_listed_anew_for_another_service_or_revision_is_from_then_on_that_ones_alone`. The agent
(`bins/agent/src/service_ports.rs`) is held to it by
`a_port_is_given_only_once_the_router_listens_on_it_for_exactly_that_revision_and_service`, which is `eager`, and
`an_unlinked_apps_port_is_taken_back_once_nothing_of_its_revision_runs_or_starts`, which is `early`. A port that another
program took first is given up for another only while nothing of the revision runs, for the same reason:
`a_port_something_else_has_is_given_up_for_another_only_while_nothing_else_of_the_revision_runs`, which is
`command-alone` too. The other two of commands are held by `command_services_tests.rs`:
`a_services_port_is_not_taken_back_while_any_command_of_its_revision_runs`, which is `command`, and
`a_command_the_router_does_not_listen_for_fails_before_it_starts_and_says_why`, which is `command-eager`. `told` is held by
`a_port_taken_back_is_given_again_only_once_the_router_lets_go_of_it`, `bound` by the tests of `app_ports.rs`.
