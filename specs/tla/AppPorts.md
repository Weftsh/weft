# `AppPorts.tla`

## What it models

When the agent tells the router where a web app listens (issue #303; `bins/agent/src/starting.rs`, `listener.rs`,
`app_ports.rs`, `restarts.rs`, and Weft's own host of a server, `crates/adapters/frameworks/src/server-host.mjs`): the
agent asking the app's port until something answers and reading a step later whose socket listens there, while the app
begins to listen or ends by itself, and another program takes the port or lets go of it, as the agent's own check that
the port was free did

## What was checked

**Yes**, every CI run that touches a spec: every state of `AppPortsMC` (130 of them: another program takes the port
twice, the app ends twice), with the app serving in the end and an end never left in the table. The agent as it was must
break: one that takes an answer for the app's when nothing listens there any more, one that takes another program's
answer for that of an app that ended, and a server host that leaves its port for good to what answered there for a
moment

## What `AppPorts` claims

- `OnlyWhereItListens`: the router is only told of a port the app itself listened on when the agent looked.
- `AnEndIsSeen`: an app that ended after it was put in the table is not left there: it serves again, or is shown as down.
- `ServesInTheEnd`: however often it ends or loses its port, the app serves in the end.

The agent connects to the port and then reads whose socket listens there, and the two are a step apart: what answered
may have let go of the port between them. It then asks again. `AppPortsMC.must-fail-trusting.cfg` is the agent as it was
until #303, which took that answer for the app's: visitors were sent to a port nothing listened on.
`AppPortsMC.must-fail-refused.cfg` is an agent that is not root as it was until #582: refused what an app that ended had
open, it could not tell whose socket it was, and took another program's for the app's.
`AppPortsMC.must-fail-leaves.cfg` is Weft's server host as it was until #733. It serves an app's default export, unless
the app started a server some way the host does not see, and it took whatever answered on the port for that one. When
that was another program's, which let go a moment later, nobody listened there any more. Now it looks again. The model
has it look for as long as something answers. The code looks for a second, and the agent, which asks every 50 ms, has
found the other program by then and picks another port.

Not modelled: an app that never listens (the start timeout ends it, and it is down), how many ports are tried before a
start fails, and a server whose tables cannot be read, or an app that runs and whose open files are not the agent's to
read, where the agent cannot tell whose socket it is and takes the answer for the app's.
