# `FreezeWake.tla`

## What it models

Freezing an idle app and waking it on one server (`bins/router/src/lifecycle.rs`, `bins/agent/src/freezing.rs`,
`crates/domain/src/wake.rs`): the router deciding an app is idle and asking the agent to freeze it, requests arriving,
being held, and leaving with their visitor while held, the wake, the agent's reconcile loop, a start that fails, the
router restarting with commands still out, and the agent restarting (an upgrade), which forgets the router's hello and
cuts the commands out

## What was checked

**Yes**, every CI run that touches a spec: every state of `FreezeWakeMC` (9,334 of them: three requests, the router
starting twice, the agent twice), with every held request answered, an app nobody waits on free to freeze again, and a
restarted agent hearing the router again. Six naive designs must break: a visitor who leaves while the app wakes counted
as held for ever, the agent freezing on its own timer, a reconcile loop that starts a frozen app, a wake sent before its
freeze is answered, commands without the router's boot, and a router that never says hello again to an agent that
restarted

## What `FreezeWake` claims

- `NoneDropped`: no request is ever sent to, or being served by, a stopped process.
- `FrozenStaysDown`: a frozen app stays stopped until it is woken, whatever the reconcile loop does.
- `HeldAnswered`: every held request is served or gets a retryable error, through the protocol and not the
  router's timeout (which has no fairness in the model).
- `HeardAgain`: a command the router sends an agent that has restarted is carried out in the end. The agent
  answers a command before any hello since it started `unheard` (not `stale`, which is a boot other than the one
  it heard), and the router says hello again and sends it once more.

The router's modes change only through `GoMode`, which takes only the steps in `ModeTransitions`;
`crates/domain/src/wake_conformance.rs` fails unless that set equals the Rust `MODE_TRANSITIONS`. The model
assumes the app does not crash: a crash drops what it was serving whatever Weft does.
`FreezeWakeMC.must-fail.cfg` keeps an agent that freezes on its own idle timer (it stops the app under a
request the router just sent); `-forgetful` a reconcile loop that ignores the frozen record; `-unordered` a
router that sends a wake while its freeze is out (the agent may take them in either order); `-unfenced` an
agent that acts on a freeze from a router that has since restarted and opened the app again; `-deaf` a router
that takes `unheard` as `stale` and never says hello again, as it did until a hand test found it: after the agent
restarted, every freeze and wake was refused until the router restarted, so it took idle apps for frozen while
they ran and told their visitors they could not start.
