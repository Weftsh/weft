# 0063: Removing a server Weft did not make

Date: 2026-12-04. Status: accepted.

## Question

A server Weft made in a cloud account could be destroyed (`weft servers destroy`, decision 0021), drained and
retired first as the autoscaler does. A server someone brought over SSH could only be connected and installed: there
was no way to take it back out of the team, short of stopping its services by hand, and even then its key went on
working. A server's key is an HMAC of its team and id (decision 0041), with nothing stored behind it, so the key the
install wrote into `/etc/weft/agent.env` opened every agent route for as long as `WEFT_SECRET_KEY` lasted, the team's
bucket among them (`/v1/agent/storage` hands a server the bucket's secret, decision 0046). The PRD names the box as
the customer's own; what does removing one do, and what must it stop?

## Decision

- **`servers.remove`** (`POST /v1/servers/{id}/remove`, `weft servers remove <id>`, the MCP tool `remove_server`), for
  any server of the team that Weft did not make in a cloud. One it made is told to use `weft servers destroy`, which
  also deletes the machine: the two verbs are kept apart because one deletes a computer and the other lets go of one.
- **Refused while an app is placed on it**, as destroying is, through the same compare-and-sets
  (`specs/tla/Autoscaler.tla`): drained, then retired only if nothing is placed, else put back as it stood. Apps do not
  move between servers yet; when they do, removal moves them off first, as scale-in will.
- **A retired server's key opens nothing.** The agent gate asks the server store whether the key's server is retired
  on every call (one point read), and answers 403, "was removed from its team". This holds for every retired server,
  destroyed and buried ones too, and stops at once on every control plane: nothing is cached. A server whose agent
  never called in is buried instead (a retired record written only if there is none), so an agent that calls in later
  is turned away too. The operator's own `WEFT_AGENT_TOKEN`, which may act as any server, is not held to this: it is
  the operator's.
- **Weft takes itself off over SSH**, with the key it made for the server and held to the host key it first saw, by
  running `weft-uninstall` as root (directly, or through `sudo -n`). Every install now leaves that script at
  `/usr/local/bin/weft-uninstall`: it stops and disables both services, kills every process of the `weft` user (every
  app and build ran as `weft`, and apps outlive their agent by design, decision 0034), removes `/var/lib/weft`,
  the agent's and router's settings in `/etc/weft`, the units, the binaries and the user, and then itself. Nothing on
  the server outside what the install made is touched: one-command self-host keeps the control plane's own settings
  in `/etc/weft` (decision 0060), `WEFT_SECRET_KEY` among them, so the folder goes only when nothing else is in it,
  and running `self-host.sh` again on a removed server connects it afresh.
- **Then Weft takes its key's line out of `authorized_keys`**, signing in with that key one last time, by the
  one-key edit of decision 0070, so nothing of Weft's is left on the box; when it cannot, the answer names the line to
  take out by hand. (Added 5 December 2026: flow 53 found the line left behind.)
- **Then Weft forgets the SSH key**, whatever the server answered: after a removal Weft holds no way into the box.
- **A server Weft cannot reach is removed all the same.** Its key stops working either way, so it is handed nothing
  more (what it was handed before is another matter: see the change of 21 December 2026 below); the answer says why
  Weft could not take itself off (the box is gone, it presents another host key, sudo
  wants a password) and to run `sudo weft-uninstall` there. The dashboard says the same.
- **Removing a removed server says so** (409, "was removed already") rather than pretending to do it again.

## Consequences

- An agent whose server was removed is answered 403 on every call and says so in its log each time it tries; with the
  uninstall run it is gone anyway.
- `weft servers list` still shows a removed server, as "removed", as it shows a destroyed one.
- A box removed and wanted back is connected again: a new id, a new key, a fresh install.

## Changed 21 December 2026: removing a server says which key it keeps

Refusing a removed server's key ends what it is handed next, and this decision took that for all of it. Its team's
bucket's secret, which it could ask for from its first call, was handed over already: the bucket takes that key from
anywhere until someone deletes it there. So `servers.remove` and `servers.destroy` answer with `bucket_key` where the team
has a bucket and the server had called in: the bucket, the key's id (never its secret), and what to do where the server is
no longer trusted, which is to make a new key, connect the bucket again with it and delete the old one. The command, the
dashboard and an MCP client show it. An autoscaler removing a quiet server says nothing: nobody asked, and no one stopped
trusting it. Servers ask for the bucket each time they use it (decision 0046), so a new key stops nothing that runs.

What another server runs is no longer in that key's reach (decision 0227); reading, writing over and deleting what
the bucket holds still is, which would end only with servers that are handed a signed URL for one object at a time. The
other things a server was handed, and what ends each, are listed beside a test that reads the agent's answers for them
(`LEFT_WITH_A_SERVER`, crates/contracts/src/left_with_a_server_tests.rs), and in the self-hosting guide under "A secret has leaked".

## Changed 22 December 2026: a removal that is refused changes nothing

A removal drained the server, tried to retire it and, where an app kept it, stood it active again. Draining ends the
server's spreads (decision 0178) and standing it active brings none back, so removing a server that only served a
production beside its home was refused, and the production lost that copy all the same, with nothing in the activity log.
A control plane that stopped between the two left the server draining, which nobody had asked for.

- **Draining and retiring are one step of the store's** (`ServerStore::drain_and_retire`), under the pool's lock: both, or
  neither, and then the server stands as it stood and its spreads serve as they did. `weft servers destroy` takes the
  same step. `weft_testkit::spread_store_contract!` holds every store to it. A spread that only starts keeps no server: it
  serves nobody yet, and ends with it.
- **The refusal counts all that keeps the server**: apps placed there, spread there, on their way there and still
  forwarded for there. It counted neither spreads nor apps on their way, and said "still runs 0 app(s)".
- A server that drains already is told to be tried again once its apps have left, not to be drained.
