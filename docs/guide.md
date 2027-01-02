# The Weft guide

Everything Weft does, with the commands that do it. To begin, follow the [quick start](quick-start.md); running
your own control plane is in [self-hosting](self-hosting.md); every operation's command, MCP tool and HTTP route is in the
[reference](../skills/weft/reference.md). Each feature names the decision record (`docs/decisions/`) that explains
it.

## Install the CLI

The `weft` command installs from a release on Linux (x86-64 or arm64) or Apple Silicon macOS, checked against the
release's `SHA256SUMS` and Weft's signature on it, and put in `/usr/local/bin`, or `~/.local/bin` (decisions 0060 and
0189). It says so where no `openssl` can check the signature, as on macOS without Homebrew's `openssl@3`:

```sh
curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/install.sh | sh
```

Point it at your control plane with `WEFT_API_URL` (or `--api`): `https://app.weft.sh` for the hosted one, or your
own control plane's address. Then `weft login`.

Behind a proxy that shows a certificate of its own, as some companies have, set `SSL_CERT_FILE` in your shell to a PEM file
with that proxy's authority. Every `weft` command goes by it where the public authorities refuse a certificate, and one it
still cannot trust ends with why. Whoever runs that proxy can then read and change what your commands send and get: your
token, variables' values, the folders and files you upload, and logs (decision 2231). Name only an authority you trust with
that. A project's `.env` cannot set it for the command.

## Servers

### Connect a server over SSH

To connect a real server, `weft servers connect <host> [--user deploy]` makes it an SSH key
of its own (the private half sealed, never shown) and prints the line that adds the public half to the server.
Then `weft servers install <id>` connects over SSH with that key, at a public address (a control plane on your own
network can be let reach private ones: [self-hosting](self-hosting.md#what-the-control-plane-reaches)), checks the
server (Ubuntu 24.04+ or Debian 13+ on x86-64 or arm64, systemd 254+, root or passwordless sudo: decisions 0016 and
0091) and installs nothing on one that fails, saying what to change. On one that passes it runs the install script as root: the agent and router as
systemd services, from a release it checks against the release's `SHA256SUMS`, and the agent dials out. The router
takes ports 80 and 443, or, when another program holds one, the next free port from 8080 or 8443, saying which
program and what to forward to it; a reinstall keeps the ports chosen and puts its release to work at once: the agent
restarts, its apps serving on, and the router hands its sockets to the new release's, refusing nobody (decisions 0060
and 0175). The server's own SSH key is kept the first
time, and a server that presents another later is sent nothing. `weft servers install-script <id> | ssh
root@<host> bash` does the same by hand, over your own SSH; as another user, on another port, it is
`weft servers install-script <id> | ssh -p 2222 deploy@<host> sudo -n bash`. The server's row in the dashboard writes it
out for you, to run where you ran `weft login`: the script holds the key that enrols the
server, which a browser is not given.
`weft servers remove <id>` takes a server back out of the team: refused while
an app runs on it, it takes Weft off the server over SSH with the `weft-uninstall` every install leaves there, forgets
the server's SSH key and refuses its agent's key from then on; a server it cannot reach is removed all the same, and
the answer says to run `sudo weft-uninstall` there (decision 0063). Where the team has a bucket, the answer also names
the bucket's key the server was handed, which goes on working: if you no longer trust the server, make a new key and
connect the bucket again with it ([a secret has leaked](self-hosting.md#a-secret-has-leaked)).
`weft servers rotate-key <id>` replaces the key
Weft holds for a server: the new one goes on and is checked before the old one comes off, so Weft is never locked out,
and the server's other keys are left as they were. `weft servers revoke-key <id>` forgets it and takes it off the
server; the agent carries on over its own connection, and rotating afterwards makes a key to add by hand.
Weft gives that key up by itself, within about a minute, once the server's agent has called in after an install: it
forgets the key and takes its line off the server, and `weft activity` says so, with the line to remove by hand if Weft
could not (decision 0251). Nothing routine needs the key; to install again, `weft servers rotate-key <id>` makes a new one
to add. `weft servers connect` and `weft servers install` take `--keep-key`, with which Weft keeps it. Servers connected
before Weft gave keys up keep theirs, until `weft servers revoke-key <id>`; `weft servers list` says under each server
whether Weft holds a key to it and keeps it. A server that
lets its user in by password is installed with `weft servers install <id> --password`, the password read from
`WEFT_SSH_PASSWORD` or one piped line: Weft signs in with it once to add its key and keeps it nowhere (decision 0070).
Every SSH session these open is in the team's activity log (`weft activity`, and the server's Diagnose) under whoever
asked, as it begins and as it ends: the user and address Weft signed in as, with its key or a one-time password, what
the session was for and how it went; what Weft hands the server is never written there (decision 0016).

To have a server you connected take SSH keys alone, as one Weft made does, run `sudo weft-ssh-keys-only on` on it: it turns
SSH passwords off and changes nothing else of how you sign in (decision 2034). It refuses while that could lock you out:
within the last seven days root, or a user in the group `sudo`, has to have signed in with a key that is still in their
`~/.ssh/authorized_keys`, and Weft's own key does not count. A sign-in from before the last change to that file, to the
server's users or to sshd's settings does not count either. So add yours, sign in with it once, then run it. Connections that
are open stay open: keep yours, and try a second one before you close it. `sudo weft-ssh-keys-only off` takes the setting
away again, and `sudo weft-ssh-keys-only status` says which it is. While it is on, `weft servers install --password` no
longer works. The command comes with the server's next release, with nothing to install, and `weft-uninstall` removes it and
leaves passwords as you set them.

To shut out whoever guesses SSH passwords on a server you connected, run `sudo weft-ssh-guard on` on it: five failed
sign-ins from one address within ten minutes shut that address out of SSH, and of nothing else, for ten minutes (decision
2042). It is off on a server you connect, until you turn it on, and on from the start on a server Weft made for you. The
command waits until it is at work, 15 seconds at most, and says so if it is not. `sudo weft-ssh-guard off` turns it off and
ends every block, and `sudo weft-ssh-guard status` says which it is, whether somebody chose that, and how many addresses are
blocked. An address somebody signed in from in the last seven days is never shut out. If you are blocked all the same, wait
ten minutes, or sign in through your provider's console and turn it off there. The command comes with the server's next
release, with nothing to install, and `weft-uninstall` removes it and its blocks.

### Keys for servers, builds and apps

Each server's agent gets a key of its own, naming its team and itself,
signed by the control plane: it acts as that server and no other, and sees only its own team's work (decision
0041). Each build and app gets one too, `WEFT_TOKEN`, naming its team, project and environment, beside
`WEFT_API_URL` and `WEFT_PROJECT`: it is how an app queues its own background jobs (`weft jobs enqueue --path
/api/email --payload '{...}'` run in production, or a POST to the API) and keeps its files (`weft blobs`), and the API
refuses it everything else (decisions 0057 and 0058). Both kinds are signed under keys derived from `WEFT_SECRET_KEY`: when it
changes ([self-hosting](self-hosting.md#changing-the-secret-key)), each server is handed a new key as it calls in, and each
app is given one with its next deploy. `WEFT_AGENT_TOKEN` is the operator's own, for an agent started by hand ([self-hosting](self-hosting.md)), and is
never written onto a server. A server's install script carries only an install key, which its agent trades for the
server's own key at its first call. The agent also makes a key pair of its own as it starts, kept where only it can
read it, and signs every call with it; that first call ties the key pair to the server, and from then on neither key
opens anything for a call the key pair did not sign. So a copy of the script, a cloud's user data, or the server's own
key read from its disk opens nothing once its server is up, and a copy used first leaves the server's own agent
refused, which the control plane logs: install the server again, or replace one Weft made in a
cloud account. Each install, by hand or by Weft, takes a script fetched for it; one fetched and never run works until a later install's agent has called with the server's own key
(decisions 0180 and 0181).

Production's key is rotated alone when it leaked (printed in a build log, committed, read off a server): `weft app-key
rotate shop` refuses the old key from its answer on, and deploys production again, as a change to production's
variables does, so its app is given the new one once that deploy is live. Visitors are served throughout; only the
app's own calls to Weft (its jobs and files) are refused until then, and a job already queued is still delivered to
the app that holds the old key. `weft app-key show shop` says when the key was last rotated, by whom, and whether
production holds the key now in use: production rolled back to a deploy from before the rotation does not, until it is
deployed again. Production that serves a promoted preview is deployed again as that. Rotating needs a token that reaches production, and an app's own key cannot rotate it (decision 0187).
The project's Settings tab in the dashboard says the same on its "Production key" line, and rotates the key once the
project's name is typed.

No app, build or one-off command reaches the cloud's metadata service, at 169.254.169.254 (and AWS's and Google
Cloud's IPv6 addresses), where a server Weft makes keeps the install key it started with and a server in AWS, Google
Cloud or Azure its instance's own credentials (decision 0179). An app that needs credentials for its cloud is given them as variables, as
on Vercel. A server that runs apps as plain processes (`WEFT_RUNTIME=processes`) gives them no network of their own, so
there they still reach it.

### Several servers

With several servers, each app (a project's production, or its previews) is placed on one when it is first built, and
is built and served only there from then on (decision 0024). It goes to a server with nothing to do before one that is
building or running a command, and of those to the one with the most free memory, so several new apps spread over the
servers that are free. When every server that takes the app is at work, it waits for the first that is done; `weft deploy
--dry-run` names the server it would go to now (decision 0247). While a deploy waits, the dashboard and `weft deployments
list` say what its server is at work on, how many builds come before it, and whether a bucket would let another server
build it now.
`weft servers list` shows each server's memory, what its apps and services set aside, which apps it holds, how many of
them run, are idle, frozen or waking, how much memory is free, and which apps that is room for (decision 0097), as each
server's row in the dashboard does: "1,800 MB free: room for 3 more productions (512 MB each) or 7 more projects'
previews (256 MB each)". It counts apps with Weft's own figures, of the kinds the server takes. With from 128 to 255 MB
free (to 511 MB on a server that takes only productions) it says "room only for an app set to less memory" (see
"Memory"), and only under 128 MB "full: new apps wait for another server". A server whose agent is from before memory
settings is full as soon as neither figure fits. Agents report their server's memory and processors; `WEFT_MEMORY_MB`
and `WEFT_CPUS` on an agent offer apps less than the whole server (the autoscaler weighs apps' CPU against the
processors, decision 0093). A server
whose agent has not called for a minute shows as offline, and its team is told once in the activity log (`weft
activity`), and once more when it is back. While its router still answers, its apps keep serving as they were and
deploys to it wait until it is back (decision 0074). Once its agent has been quiet half a minute and its router
answers nothing either, the server has failed: its apps start at once on the team's other servers that have room,
each one told in the activity log, and their names point there within seconds. Its team is told then that it went
offline, even if it is back within the minute, and told it is back once its agent calls again; with `weft alerts add`
both are mailed too. An app no other server has room for waits for one, which the autoscaler adds when a cloud is
connected (decision 0177). A server
takes production apps, previews and builds until you say otherwise: `weft servers label srv_2 preview` keeps
production off it. Label one or more servers `build`, the others `prod` or `preview`, and connect a bucket, and every
deploy is built on a build server and kept in the bucket, and the server that runs it takes it from there and is ready
once it has it, so the servers that run apps stay calm while builds run. A build that fails there fails the deploy,
naming the build server, and the app's server builds nothing; with no build server online, or no bucket, the app's
server builds it itself (decision 0094). A build may hold programs compiled for the processor it was made on, so a build
server builds only for servers with its own kind, x86_64 or aarch64: with servers of both kinds, label a build server of
each, or a server with none of its kind builds its own deploys. It also shows where each server is reached: its agent reports the address its route to the
control plane leaves from, which on most servers is their public one, or `WEFT_PUBLIC_ADDRESS` on a server
behind NAT: add `WEFT_PUBLIC_ADDRESS=<its public address>` to `/etc/weft/agent.env` there and run `systemctl restart
weft-agent`, once, as installing Weft on it again keeps that line. That is where Weft points the names of the apps it
serves (decision 0050).

You need not label anything for a deploy to skip a queue: once a bucket is connected, a deploy whose server is at work
on another build or a `weft run` is built at once on one of your servers that has nothing to do, and the app's server
takes it from the bucket and puts it live. The app stays where it is. The idle server has to carry `build`, as every
server does until you label it, and to have the same kind of processor. The build **and the `release:` command** then
run on that other server: a database that lets in only the app's server has to let in your other servers too. To stop
it, label servers without `build` (`weft servers label srv_2 prod,preview`): one without `build` never builds for
others, and if none of your servers carries it, each builds its own. Two deploys of one app are always built one after
the other, so their `release:` commands never overlap.

### Servers in your own cloud account

To let Weft create servers in your own cloud account instead (decision 0021):
`HCLOUD_TOKEN=... weft clouds connect hetzner --region fsn1 --max-servers 3` (or `digitalocean` with
`DIGITALOCEAN_TOKEN`, `vultr` with `VULTR_API_KEY`; the token can also be piped in), then
`weft servers create hetzner`. The server installs Weft on its first boot with cloud-init, no SSH, and shows as
`provisioning` until its agent calls; `weft servers destroy <id>` removes it. Weft never runs more than the
account's limit, and lists and removes only servers it made. When the token is about to run out, connect again with a
new one of the same account (on Hetzner, the same project): one that does not see the servers Weft made there is
refused, as Weft would take them for gone while you are billed for them. If they are gone, or you will remove them
yourself, add `--leave-servers` (in the dashboard, Connect all the same). Unless you pick another, Weft makes servers
of 2 vCPUs and about 4 GB (`cx22` on Hetzner, `s-2vcpu-4gb` on DigitalOcean, `vc2-2c-4gb` on Vultr). To pick another size, see what the provider offers in the
region with `weft clouds sizes-for hetzner --region fsn1` (with the token, before connecting) or
`weft clouds sizes hetzner` (once connected), and connect with `--size <size>`, or change a connected account's with
`weft clouds size hetzner <size>`: the servers made after are of it, and those already made keep theirs. On the
dashboard's Servers page the choice waits under "Advanced" when connecting, and "Change size" on the account's row
changes it (decision 0191). A server Weft made is locked down on that first boot
(decision 0108): nothing reaches it from outside but SSH and the router's two ports, SSH takes keys alone (add yours
from the provider's console, which still takes the password the provider sent), security updates install themselves
every day without restarting it, and a few kernel settings are kept to their safer side. A server you connect is
left as you keep it. To reach a provider's API through a proxy, set
`WEFT_DIGITALOCEAN_API_URL`, `WEFT_HETZNER_API_URL` or `WEFT_VULTR_API_URL` on the control plane; the e2e stack
points all three at a stand-in (`tools/e2e/cloud.mjs`).

Weft asks the provider before it connects anything (decision 0171): a token it refuses, or a region where it makes
no server of Weft's size (`cx22` on Hetzner, `s-2vcpu-4gb` on DigitalOcean, `vc2-2c-4gb` on Vultr), connects nothing,
and a refused region is answered with the regions it does have. Give Weft the narrowest token the provider allows:

- **DigitalOcean**: a personal access token with custom scopes `droplet:create`, `droplet:read`, `droplet:delete`,
  `image:read`, `tag:create`, `sizes:read` and `regions:read`, and for an [edge address](#one-address-for-every-app-edge-mode)
  `reserved_ip:create`, `reserved_ip:read`, `reserved_ip:update` and `reserved_ip:delete`. Give it an expiration,
  and connect again with a new token before it runs out. Every droplet Weft makes there carries the tags `weft` and
  `weft-team-<slug>` (the team's id, sanitized). Add those tags once to a Managed Postgres, Redis/Valkey or Cloud
  Firewall trusted-sources list so access keeps working as Weft scales servers up and down; the dashboard's Servers
  page shows them with Copy buttons (decision 0201).
- **Hetzner**: a Read & Write token of a project kept for Weft's servers alone. A Hetzner token opens its whole
  project, so a project of its own keeps Weft out of everything else.
- **Vultr**: an API key of an organization user kept for Weft, whose policy allows `compute.instance.Create`,
  `compute.instance.Read`, `compute.instance.List`, `compute.instance.Delete` and `account.plan.List`, and for an
  edge address `network.reservedip.Create`, `Read`, `List`, `Update` and `Delete`. Give it an expiration date, and
  connect again with a new key before it runs out.

### Scaling

Scaling works at two levels. First, an app gets more replicas on its own server as traffic grows (decision
0035). The router sends each request to the replica with the fewest in flight, and the agent runs enough
replicas that none has more than eight at the busiest moment of the last ten seconds, or fewer where the app's
answers say a replica takes fewer (decision 0170). Once the app has answered ten requests one at a time, the
agent keeps the middle one's time as its calm speed; when requests wait at a replica and the middle answer takes
twice as long as that, and at least 50 ms, a replica counts as full at one fewer than the most it held. So an
app that answers one request at a time gets a second replica with four waiting. What the agent learnt lasts
until the app answers one at a time on a single replica again, or is deployed again. It adds replicas at once,
up to eight or what the server's memory fits, and removes them one a minute once traffic is calm. A deploy
starts as many replicas as production runs, and the old ones leave only once the router has let go of them, so
no request is dropped. Workers run once, and crons fire once, however many replicas there are.

A server that comes back with a new data folder (a disk replaced, the server reinstalled) builds its apps
again by itself (decision 0036). It tells the control plane which routed revisions it has no build for, and
each is built there from the commit it was deployed at, so it serves the same code; the deployments are left as
they were.

Second, a connected account is autoscaled (decision 0025): every half minute the control plane looks at the pool, and
when apps and services set aside more than 80% of the memory on active servers, or the apps waiting for a server do not
all fit on the ones there are, it adds a server there, within the limit. It adds none for an app larger than a server of the
size it makes there, which would wait beside that one too (decision 1678): that app's deploy says how much memory those
servers have, and to lower its own or pick a larger size. Where a server Weft made is being drained and has room for such an
app, it is kept, and the app gets it. An app that already runs waits for a server too, once its next
deploy needs more memory than any of your servers has left (decision 0257): the server is added, the app moves there, and
the deploy goes live, while the version that runs goes on answering. None is added where something else than room keeps the
app on its server, such as a custom domain that reaches it by that server's address, nor once a move of it was cancelled for
that deploy (decision 1679): deploy the app again to try once more. It weighs load as well (decision 0093): a server running two or
more apps is busy when they use more than 80% of its processors for three minutes running, when one of them answers
at least twice as slowly while asked half as often again, or when their requests are rising fast enough to fill it within ten
minutes, about the time a new server takes to take its first app. Then the busiest app (the slow one, when that is
the reason) moves to a quiet server with room, as a drain's apps do, or a server is added for it and the app moves
there once it has called in. Some server always keeps room for one more production app (512 MB), so a deploy lands on
headroom rather than on a booting server. Where there is nothing else to do, and before it says that it holds at the
limit, it evens servers out (decision 0246): while one server has 30 points more of its memory set aside than another,
one app moves from the first to the second, as a drain's apps do, to a server labelled for it, and the next goes five
minutes after that at the soonest, once it runs there. An app moves for this once a day at most, and one whose move was
cancelled is left alone as long. A production that a custom domain reaches by its server's address stays, and so does an
app deployed from a folder while your team's bucket does not hold its build, since no other server can get its build: neither moves off a
busy server either, and the next app goes in its place. An app whose next deploy
waits for more memory than its server has left stays too: moved, that deploy would go live with less than you set (decision 1846). With the account at its limit, one server nearly empty and nothing that can
move there, `weft clouds list`, the Servers page and the activity log's line that it holds say why, and what would help
(decision 0254): a label to add, a server to drain (named only where your other servers can take everything on it),
autoscaling to turn on. Agents say how many processors they have (`WEFT_CPUS` on the agent says otherwise). `weft activity` says what it did and why, with the
figures, beside every change people made, under who made it (decision 0029). `weft clouds scaling hetzner dry-run` makes it only say what it would do (`off` leaves the account to
you). In either, a server whose agent never calls in is not removed for you: `weft activity` and a mail say that it is
billed, and how to remove it. When the load is low, a server Weft made is drained and then destroyed: its apps move to your other servers
first, one at a time (decision 0071). A server that runs an app deployed from a folder while your team's bucket does not hold its build, or a
production that a custom domain reaches by that server's address, which only you can point elsewhere, is kept, and
another one goes if it can. So is one with an app that fits nowhere else, and `weft activity` says so, and one with an app whose next
deploy waits for memory. `weft servers drain <server>` moves a server's apps off by hand (`weft servers
undrain` stops it, letting the move under way finish). It is refused, and moves nothing, while an app on the server was
deployed from a folder and your team's bucket does not hold its build: connect one with `weft storage connect`, to
which a build made before goes on its own within minutes, or deploy the app from its repository. And `weft servers destroy` refuses a server that still runs any. With edge mode on, one that visitors still reach by the
edge address is left draining until your provider has moved the address: destroy it again then. Servers you connected yourself are never removed. A server whose agent has not called in 15 minutes after it was made
is given up on and destroyed, and a server whose creation went unanswered keeps its place under the limit until
the provider is asked what it holds, within ten minutes, so nothing is billed unseen or made twice (decision 0038);
until then `weft servers destroy` says it cannot tell yet, and asks you to try again.

### A busy production on several servers

A production that keeps its server busy, by the same signs as above, also runs on another of the team's servers: a
spread (decision 0178). It needs no cloud: the autoscaler spreads across the servers the team has, and on a team
with a cloud connected it spreads to a quiet server before it moves an app there. The server the production
was placed on stays its home, which builds it and runs its crons, workers, background jobs and one-off commands; a
spread runs only its web processes, from the same build (taken from the bucket, or built there from the same commit
when the team has none). Weft's names point at the home and every spread serving, so visitors are shared between
them, and a router whose own replicas cannot serve a request yet, a spread still starting, sends it on to another
of the app's servers over the encrypted channel between the team's routers. `weft activity` says "spreading shop's
production from srv_1 to srv_2", with the figures; `weft servers list` reads "shop (spread from srv_1)" under srv_2,
with ", starting" or ", leaving" while it is either, and `weft deployments list shop` and the dashboard say
"running on srv_1 and srv_2". A deploy goes live once the home runs it; each spread then takes its build, and until
it runs it, its router sends its visitors on and the deployment reads "running on srv_1; srv_2 sending on". If the
home fails, a spread already serving becomes its home and goes on serving, with nothing to build or start ("kept
shop's production serving on srv_2, its home now").

Once every server the production runs on is quiet again, and its requests are not rising, its newest spread leaves
("shop's production leaves srv_2"): the names stop pointing at it, it serves whatever still reaches it for ten
minutes, and then it stops. `weft servers drain` ends a server's spreads the same way. The autoscaler waits five
minutes after each change before the next, so a spread and its end never flap. Previews and private projects never
spread (making a project private ends its spreads), nor does a production deployed from a folder while the team has no
bucket, whose build no other server can get, and a server whose agent is from before spreads gets none until it
is updated.

### One address for every app (edge mode)

With one or more online production servers in a connected account, edge mode gives every app one permanent address
(decision 0086): `weft edge enable --cloud hetzner` takes a floating address from the provider (a Floating IP on
Hetzner, a Reserved IP on DigitalOcean or Vultr) and puts it on the server there with the most room as the holder
(and assigns the next server as standby when a second server is online, or automatically as soon as one joins).
The holder answers at it, and Weft's names point at it. The standby takes it when the holder's agent has not called Weft
for a minute and its router does not answer either, or as soon as the agent says that the router stopped or the server
leaves the pool. A holder whose agent alone is quiet goes on answering visitors, so it keeps the address for five
minutes; then the standby takes it, as the holder no longer hears of apps that move. When neither can hold it, another
of your servers there takes it. While no server's agent reaches Weft, the address stays with one whose router answers;
only when none does do the names point at each app's own server. Each server that may come to hold it knows ahead of
time where every app runs, so it answers for all of them from the first connection: those Weft made in that account, in a
region the provider routes the address to, that take production. A connection for an app on another of your servers is passed on whole by the holder, its TLS untouched, with
a PROXY header naming the visitor, so that app's firewall and access log see who it was. A production spread across
servers (above) is passed to each server serving it in turn, connection by connection, and an edge server that runs it
answers its own turns. `weft edge` says who
holds it; `weft edge disable` points every name back at its own server and gives the address back two minutes
after the last of Weft's names has left it. Until then your cloud bills it, and the account cannot be disconnected. If a name still leads there ten minutes after
you turned edge mode off, as the DNS provider has not taken Weft's change of it, the team reads why once, in its activity log
and by mail. The provider then gives that address to another customer, so
`weft edge disable` lists each custom domain whose A record may be it, with the record to make instead. The Servers page in the dashboard does the same.

## Deploying

### On every push, with a comment on each pull request

To deploy on every push, set `WEFT_GITHUB_WEBHOOK_SECRET` on the control plane and add a webhook to the
repository on GitHub: payload URL `https://<control plane>/v1/webhooks/github`, content type
`application/json`, the same secret, the push and pull request events. Each pushed branch deploys at its
commit: the project's production branch goes live when it is ready, other branches get their preview (decision
0007). The repository's own `vercel.json` (or `platform.json`) may skip a push, as on Vercel: a branch whose
`git.deploymentEnabled` is off, or one its `ignoreCommand` exits 0 for, run in the project's folder with Vercel's
`VERCEL_GIT_COMMIT_REF`, `VERCEL_GIT_COMMIT_SHA` and the rest, on a checkout holding the branch's last 10 commits.
A skipped deploy says what skipped it and never goes live; a deploy someone asks for builds whatever the rules
say (decision 0068). Every open pull request gets one comment with its preview's link and how its build stands,
edited as builds finish (decision 0032): written by the team's installation of Weft's GitHub App ([self-hosting](self-hosting.md#github-sign-in-the-github-app-and-webhooks)) with a token
for that one repository (decision 0092), or, for a repository no installation of the team covers, with
`WEFT_GITHUB_TOKEN` when the control plane has it (a fine-grained token with "Pull requests: write" on the
repositories; where anyone may sign up, it comments for the operator's own team alone).
Once a preview is routed, the server that built it requests its front page
through its router and takes a screenshot of it in headless Chrome, and the comment shows both; the deployment
keeps how it answered (decision 0084). `WEFT_SCREENSHOT_IMAGE` on the agent names another Chrome image, or none
when empty.

A branch deleted on GitHub takes its preview with it 7 days later, also in a project whose auto-deploy or branch previews
are off: its address then answers 404, `weft deployments list` says that `github` removed it, and the team's activity
says why. Any push of the branch before that keeps the preview; at the commit it had, nothing is built. Until then
`weft deployments list` (MCP `list_deployments`, as `goes_at`) and the project's Deployments tab say which day it goes,
and a changed variable leaves that preview on the old values, and says so. Production, the project's production branch and what
you deploy of the branch by hand in those 7 days are not touched (decision 0258). Weft hears of a deletion only from the
GitHub App or the webhook: without either, and for a branch deleted before Weft did this, remove the preview yourself
with `weft previews remove shop feature/login`.

A project has at most 100 deploys and one-off commands waiting for a server or running at once (decision 0184). One more
is refused, saying so, until one of them ends; a push past it deploys nothing, which the team's activity says.

### From your own machine

On your own machine, `weft link shop` ties a folder to a project (or `weft link` finds it from the git remote), so
`weft deploy`, `weft logs` and `weft env list` there need no name, and `weft dev` runs the app with the project's
preview variables at `http://<branch>--shop.localhost`, the command a deploy would find (`devCommand` or the
framework's `dev` script) (decision 0033). Variables that would steer the programs on your machine before the app
starts, such as `NODE_OPTIONS`, are left out and named: `weft dev --allow-env NODE_OPTIONS` lets one through.

`weft deploy shop --folder .` deploys a folder as it is on this machine, committed or not, a git checkout or not
(decision 0096): what `git add -A` would commit, or outside git everything but `.git`, `node_modules`, `.weft` and
`.env` files, at most 100 MB packed; in a checkout git cannot read, it stops and says why. It goes straight to the
team's bucket by a URL the control plane signs, or, for a team with no bucket, to the control plane, which holds it
only until its build has ended, and at most 20 folders of a team at once (500 MB of them); the server that builds it
checks it against what was packed before unpacking it. Add `--branch feature/login` for a preview, or `--dry-run` to
see what it would deploy and send nothing. A folder deploy has no commit to build again. With the team's bucket,
another server takes its build from there, so the app moves, spreads and starts elsewhere when its server fails, as any
other does. Without a bucket, only the server it was first deployed on runs it.

### Going back

`weft deployments list shop` lists a project's deployments, production's marked. `weft rollback shop` puts production
back on the deployment it served before, and `weft promote shop <id>` on any that is ready; the project's
Deployments tab in the dashboard does both. Neither builds anything where the server still has that deployment's build:
production serves it within seconds, with the variables it was built with.

A preview is the exception. `weft promote shop <a preview's id>` builds its commit again as production's, with
production's variables and production's own `WEFT_TOKEN`, and production serves that build once it is ready. Until then,
and if the build fails, it goes on serving what it did. The preview stays as it was, at its own address, with a preview's
variables and key. One deployed from a folder has no commit to build again, so promoting it is refused: deploy the folder
to the production branch instead. An app that was promoted before Weft did this still runs with the preview's variables
and key: `weft app-key show shop` says so, and promoting it again ends it. A rollback passes over it, to the deployment
production served before (decision 0248).

After a rollback, production stays put: builds of the production branch that finish wait, and none goes live until someone promotes a deployment, which lets the next
ones go live by themselves again (decision 0040). Both need a token that reaches production. What to do when something
else goes wrong, Weft itself included, is in [self-hosting](self-hosting.md#when-something-goes-wrong).

A server may no longer have the build: one short of disk removes those that nothing is routed to. It then takes the build
from the team's bucket or builds it again from the same commit, once any build already running there has ended, and
until that is done it goes on serving the deployment it served before (decision 0036). So visitors still get the one
you left for as long as the build takes, and while it fails, which is tried again every ten minutes.
`weft deployments list shop` and the Deployments tab say which one they get, and why the build failed (decision 0222). A
deployment made from a folder has no commit to build again: another server takes its build from the team's bucket, and
where the bucket does not hold it, or the team has none, only the server it was first deployed on runs it.

### Stopping an app

`weft projects stop shop` ends all of an app without deleting anything, and `weft projects start shop` brings it back as it
was (decision 1829). In the API these are `POST /v1/projects/{name}/stop` and `/start`, in MCP `stop_project` and
`start_project`. Only a person or the operator may: an agent token is refused, also one that reaches production.

**What stops** is the whole project: production and previews, their web processes, workers, crons and background jobs.
Visitors get a page that says the app is stopped, with status 503. A cron that runs a command and is halfway ends by
itself first, and the times a cron missed are not made up for. Background jobs wait, and are delivered after the start.
`weft run` still works, as for a migration of the database.

**What stays**: its variables, settings, domains, certificates and deployments. Its memory stays set aside on its server,
so a start never fails for want of room, and what you pay does not change.

`weft projects get shop` says "is being stopped" until every server of the team has said that nothing of the app runs
there, and names those that have not. Then it says "was stopped"; with `--json`, `stopped.state` goes from `stopping` to
`stopped`. To move a worker or a cron here from another host, or away, so that it never runs in both places: stop the one,
wait for "stopped", then start the other.

While it is stopped:

- A push builds nothing, and the activity log says why. Previews are not built either.
- `weft deploy shop` builds the production branch, and starts the app with that build as it goes live. So a fix goes out
  without the broken version running first. Stop the app once more, and that deploy does not start it.
  An agent token that reaches production, a CI job's too, may ask for this deploy and so start the app: if it is to stay
  down, revoke that token (`weft tokens revoke <id>`).
- `weft rollback shop` moves production to the deployment before, and leaves the app stopped.
- A changed variable is kept. Start the app, then deploy to take it.

### Builds: frameworks, Node and the build cache

A repository needs no deploy config. Weft reads `package.json` and the lockfile, picks the package manager
(npm, pnpm, Yarn or Bun) and the framework (Next.js, Astro, SvelteKit, React Router, Nuxt, Nitro, Remix, Hydrogen, Vite,
any of Vercel's static-site generators, or a Node server with a `start` script), then installs, builds and serves it with that
framework's preset, as Vercel does. The static-site generators are Vercel's, found in Vercel's order: Gatsby, Hexo, Eleventy,
Docusaurus, Preact, Dojo, Ember, Vue, Scully, Angular, Ionic, Polymer, Svelte, Create React App, Gridsome, UmiJS, Sapper,
Saber, Stencil, Brunch, VitePress, VuePress, Parcel, Sanity and Storybook. Each builds with the `build` script, or its
own command where there is none (Storybook always with `storybook build`), and is served from its framework's folder (an
`outputDirectory` of yours names another: `dist`, `./dist` and `/dist` are all the project's `dist`, as on Vercel, and one
outside the project stops the deploy); for
Docusaurus, Angular and Polymer, that is the folder in it the build leaves, as on Vercel (decision 0145). They route as
Vercel's presets do, too (decision 0146): a single-page app's every path that no file, function or rewrite of yours takes
is its `index.html` (a Create React App's missing `/static/` file stays a 404), and its hashed files carry the preset's
cache headers, beneath any header your `vercel.json` sets. A Gatsby site on Gatsby 4 or later is built as Vercel builds
it (decision 0147): its redirects, trailing slash and path prefix route as on Vercel, a miss gets its `404.html`, pages it
renders on request (SSR, and DSG, rendered on every request for now) render through Gatsby's own engines, and its Gatsby
Functions answer under `/api/`; its own `onPostBuild` still runs first. A Hugo or Zola site
needs no `package.json` (decision 0157): the server fetches the Hugo or Zola Vercel would use, at the release
`HUGO_VERSION` or `ZOLA_VERSION` names among your variables (`weft env set docs HUGO_VERSION 0.139.0`), else Vercel's
default (Hugo 0.58.2, Zola 0.13.0), from their GitHub releases, checks it (Hugo against the sums its release publishes,
Zola against a sum Weft pins or the digest GitHub keeps), and keeps it on the server as it keeps Node. The site builds
into `public`, or the `publishDir` Hugo's config names, and the deployment says which release it ran. A Jekyll site
(a `_config.yml`) or a Middleman site (a `config.rb`) needs no settings either, with or without a `package.json`
(decision 0158): it builds on Ruby's official image, Ruby 3.3 pinned by its digest, which the server pulls once with
buildah and keeps, so the gems its `Gemfile` names install with `bundle install` into the project's `vendor` folder,
compiling what they need, and are kept for the next build, as on Vercel. Jekyll builds into `_site`, or the
`destination` its config names, and Middleman into `build`. `WEFT_RUBY_IMAGE` on the agent names another image (a
mirror, or another Ruby), or none when empty; a server whose builds do not run in containers, or that lacks buildah,
builds no such site and says why. A server made for
Vercel needs no `start` script either: with Express, Hono,
Fastify, Koa, H3, Elysia or NestJS among its dependencies, Weft runs the first of `app`, `index`, `server`,
`src/index`, `src/app` and `src/server` (`.js`, `.ts` and their kin; NestJS looks in `src/main` first) that imports
it, through a small host that serves whatever the file exports, an app or a `fetch`, or holds a `listen` of its own
to the port Weft gives it, and the files in `public` are served before it, whether committed or written by its build. A `server.js` or `src/server.js` with no
framework runs the same way (decision 0133). A Hydrogen 2 storefront (`@shopify/remix-oxygen`) runs its Oxygen
worker through the same host, after the files in `dist/client`, with no cache and Shopify's demo store and a known
session key until the project sets `PUBLIC_STORE_DOMAIN` and `SESSION_SECRET`, as on Vercel (decision 0143). With `"bunVersion": "1.x"` in `vercel.json`, or `engines.bun` in
`package.json`, such a server runs on Bun, and so does the server a Nitro or Nuxt app builds, with Bun fetched beside
the package manager that installs it; `engines.node` keeps it on Node, as on Vercel (decision 0134). A Nitro or
Nuxt app builds that Node server: its build is not told it is on Vercel (no `VERCEL` or `VERCEL_ENV`, which Nitro and
`@nuxt/image` read as a reason to build for Vercel's platform), unless the project sets them, and a preset its config
names still wins (decision 0138). A `vercel.json` or Procfile that leaves build settings out gets them from
the same preset; what it sets always wins (decision 0011). Next.js runs as its own server (`next start`, on the port Weft gives it, never the app's own start script, which Vercel never runs), so ISR,
`/_next/image` and route handlers work as Next.js defines them, their caches beside the revision and in the team's bucket when one is connected (decisions 0075 and 0106). A project in a monorepo names its directory, as
Vercel's Root Directory does: `weft projects create site --repo acme/monorepo --root-directory web/site`
(`weft projects update` changes it for the next deploy). Its config is read, its commands run and what it
serves is found there; its package manager is the workspace's when the folder names none (the lockfile or
`packageManager` in the nearest folder above). Each project's production branch is the one it names, as
`weft projects create shop --repo acme/shop --production-branch trunk` does; else its repository's default branch,
when Weft's GitHub App reads the repository; else `main`. Every other branch deploys a preview. `weft projects
update --production-branch`, or the dashboard's Settings tab, moves it from the next deploy: a deploy is
production's or a preview's from the moment it is made, and a build already under way stays what it was (decision
0065). A project can set its own build settings, as Vercel's dashboard does: `weft projects update site
--build-command "npm run export" --output-directory out` (also `--install-command` and `--dev-command`; `""` clears
one), or the dashboard's Settings tab under "Builds with". They are used where the repository's `vercel.json` or `platform.json` leaves the same setting unset, and the
framework's preset fills what both leave unset; a setting the file overrides is named in the deployment's warnings,
and a Dockerfile, which says how its app is built and run, uses none of them. Each build reads them as it starts, as
it reads the project's variables, and `weft dev` runs the project's dev command where the repository names none
(decision 0098), once you have accepted it for your machine with `weft dev --accept-command`.

The server needs no Node of its own: the agent fetches the one each repository asks for (decision 0090). It reads
a project's Node version override when set, else `engines.node`, else `.nvmrc`, else `.node-version` (`20.x`,
`^20.11`, `lts/*`), and chooses the newest LTS release that satisfies it, or Node 22 LTS when nothing asks. The
package manager is the one `packageManager`
names (`pnpm@9.15.0`), else the lockfile's: for pnpm, the newest release of the major its `lockfileVersion` was
written by, as Vercel chooses it (`'9.0'` builds on pnpm 10, `'6.0'` on pnpm 8), else its latest. Node comes from nodejs.org, checked against the release's
`SHASUMS256.txt`, and package managers from the npm registry, checked against its integrity and any hash
`packageManager` pins. Each is kept under `<data>/toolchains` until nothing has used it for 30 days. The build's log
says "Node 20.20.2, fetched from nodejs.org", or "kept on this server". The build, the app, `weft run` and a rebuild
on another server all run on those exact versions, and `weft deployments list` and the dashboard say them: "runs on
Node 20.20.2 with pnpm 9.15.0". A range no release satisfies, or a download that does not match its sum, fails the
build, saying so. `WEFT_NODE_DIST` and `WEFT_NPM_REGISTRY` name a mirror. `WEFT_NODE_DIST` set empty turns this off,
for a server that cannot reach either: builds then use the server's own runtimes. An app built from its Dockerfile runs
on what its image has.

The build command, a release command and `weft run` find the programs the project's dependencies installed by their
names alone, as Vercel's builds do: every `node_modules/.bin` from the app's folder up to the top of the repository is
first on their `PATH`, nearest first, so `"buildCommand": "storybook build"` runs the workspace's Storybook. The install
command runs without them, on the package manager the build was given.

Each build starts from what the project's last one kept, as on Vercel (decision 0079): its package managers'
downloads, in the home every command is given, and the folders its framework caches its work in, as Vercel keeps them
(`.next/cache` for Next.js, `.cache` and `public` for Gatsby, `.cache` for Eleventy, `.nuxt` for Nuxt; decision 0155),
unless the commit holds one of them, production's and previews' kept apart (a preview with nothing of its own starts
from production's). Servers keep it under
`<data>/cache/<project>`, and in the team's bucket too when one is connected, so a server new to the project starts
warm. The build's log says which it started from; `VERCEL_FORCE_NO_BUILD_CACHE=1` among the project's variables starts
from nothing, and a cache grown past 5 GB, Vercel's limit, is dropped. Every build runs at one path, `/weft/build`, as
every build on Vercel runs at `/vercel/path0`, so a cache that writes down where its files were (webpack's, in Next.js
and Gatsby) finds them in the next build (decision 0156).

### platform.json, and Vercel's Build Output API

A repository can instead say all of it in one file of Weft's own, `platform.json` (decision 0061): vercel.json's
keys that Weft applies, said the same way, and a Procfile's processes as `processes` (`web` takes HTTP traffic,
`release` runs before a revision takes traffic, any other name is a worker). A deploy that runs only workers, or commands on
a schedule, has no website: its address answers 404, and nothing of the repository is served. To serve files beside
them, name their folder in `outputDirectory` (`.` for the project's own). It comes first: a `vercel.json` or
Procfile beside it is named on the deploy as not used. Every key is checked against its schema
(`skills/weft/platform.schema.json`, served at `https://weft.sh/schema/platform.json` for `$schema`), so a key
Weft does not know stops the deploy and names where it is, where in `vercel.json` it would be a warning. It is
committed in plain text: a variable whose name says it is a secret gets a warning to set it with `weft env set`.
In either file, a rewrite, redirect or header rule's `has` and `missing` are judged as a build output's are (decision
0151): a value is a pattern the whole value matches, or tests it must pass (`{"eq": "admin"}`, `pre`, `gte` and the
rest), and a condition Weft cannot read stops the deploy, as it does on Vercel. What a `has` condition captures fills
the rule's destination and header values by name (decision 0152): a key given no value as `:key`, a value's named group
as `:group`, and a host matched by a pattern as `:host`; a query parameter's value arrives escaped. A rewrite whose
destination says none of its parameters hands them on in its query (`/blog/:slug` to `/post.html` asks for
`/post.html?slug=hello`), and the visitor's query goes over the destination's (decision 0153). A rewrite's or redirect's
`env` lists the project's variables its destination fills where it says `$NAME` (`"destination": "$API_ORIGIN/:path*"`,
`"env": ["API_ORIGIN"]`), each environment's own value; a name it does not list is left as written, and the router is
given only the variables some route lists (decision 0154). A rewrite's destination is a path of the app's own, from its
root (`/docs/intro`): one written any other way (`index.html`) is read from there too, with a warning.

A build that leaves `.vercel/output` (Vercel's Build Output API v3, which SvelteKit's `adapter-vercel` and
`adapter-auto` write, Astro's `@astrojs/vercel`, and Nitro and Nuxt when their config names Vercel's preset) is
served from it, as Vercel would (decision 0023): its
`config.json` routes decide between its static files, a redirect, and its Node functions, which run in one
host process per deployment that the agent writes beside the build and freezes and wakes like any app. Edge
functions run in that host too, under Node, until workerd does (decision 0027), and the deploy says so.
Middleware, as Next.js writes it, runs before the routes go on: it can redirect, refuse, rewrite, or let the
request on with headers and cookies of its own (decision 0048). Each function is held to its `maxDuration`, from
vercel.json's `functions` (`api/*.js`, `app/api/**/*`) or its own `.vc-config.json`: a request it runs past is
answered 504 (decision 0067). What functions are sent is held in memory they all share, so the bodies they read whole may
hold a quarter of it between them: one request may carry 112 MB in production and 56 in a preview, and a larger one is
answered 413; one that comes while others hold the room is answered 503 and may try again, and a request under 1 MB is
let in beside them. A body that stops coming, or comes slower than 256 KB a second, is answered 408 when others need the
room it holds. `"functions": { "api/upload.ts": { "maxBodySize": 200 } }` in `platform.json` says another number of MB
for the functions it names, and a body its function takes as a stream (`request.body`, `req.pipe`) counts for nothing
(decision 0233). An answer a function streams from a `Response` is made as its visitor takes it, and goes on
to its end when they leave, so that what it does there is done, for as long as its `maxDuration`, or 5 minutes where it
has none (decision 0023). Then, or as soon as they leave where the function's `functions` entry says
`"supportsCancellation": true`, `request.signal` aborts and the stream is cancelled. A function with a `.prerender-config.json` (SvelteKit's, Astro's
and Nuxt's ISR,
Gatsby's deferred pages) has its answers kept by the router, as Vercel keeps them (decision 0148): a page is rendered
once for each path and query it is asked by (SvelteKit's routes add a `?__pathname=`), answered again until its
`expiration`, and rendered again behind the stale page after that, one render at a time; its `bypassToken` skips the cache as a `__prerender_bypass` cookie and renders the page again now as an
`x-prerender-revalidate` header; every answer says how it was found in `x-vercel-cache` (`HIT`, `STALE`, `MISS`,
`PRERENDER`, `BYPASS`, `REVALIDATED`). The kept pages go to the team's bucket with its other caches. A route's
`transforms` change the request's headers, its query and the path its function is given, and the response's headers,
as the route matches (decision 0149): SvelteKit's first route takes a visitor's own `__pathname` away, so a page is
kept by the page its route names. The headers that say who signed in and that frame a message are never changed. A
route's `has` and `missing` match it only to the requests that hold a header, cookie, query parameter or host it asks
for, or lack one it must not see, each value matched whole, its named groups filling the destination (decision 0150);
a route whose condition cannot be read is left out and named on the deploy, but middleware runs without it. A route's
`env` fills each `$NAME` it lists in its `dest` and headers, and a transform's in its `args`, from the project's
variables (decision 0154).

### Functions in api/

A project made for Vercel can keep its server code as functions in `api/`, one file each, and deploy with no
configuration (decision 0135): `api/hello.js` answers `/api/hello`, and `api/users/[id].ts` answers `/api/users/42`
with `id=42` in its query, beside the site's own files. Each runs in the same host as a build output's functions, on
the Node the repository asks for, called as Vercel calls it: a default export with Node's `req` and `res` and
Vercel's helpers (`req.query`, `req.cookies`, `req.body`, `res.status`, `res.send`, `res.json`, `res.redirect`; turn
them off with `NODEJS_HELPERS=0`), or web-standard handlers (`export function GET(request)`, or `fetch`), or an edge
function (`export const config = { runtime: 'edge' }`). vercel.json's `functions` gives each its `maxDuration` and
its `supportsCancellation`, as above. Files in a folder, or with a name, that starts with `_` or `.` are not
functions, so `api/_lib/db.js` is for them to import. Nothing in `api/`, nor `package.json`, the lockfiles or
`README.md`, is ever served as a file. Two functions that would answer the same path (`api/user.js` and
`api/user.ts`) stop the deploy, in Vercel's words. Weft runs the Node ones: a Go, Python, Ruby or Rust function is
named on the deploy and answers 404 (run such an app from its Dockerfile). Beside a server made for Vercel (an
Express, Hono, Fastify, Koa, H3, Elysia or NestJS app), and beside the Node server of Next.js, Nuxt, Nitro, SvelteKit
(`adapter-node`) or Astro (`@astrojs/node`), the functions run in the server's own process, on Node or Bun as the
server does, and answer their paths, with every other path left to the server, as on Vercel (decisions 0136, 0137).
The rest of `/api` is answered 404, as Vercel answers it, so a Nuxt or SvelteKit app's own routes under `/api` are
not reached while `api/` holds functions; Next.js alone keeps its own API routes there. A framework's server has them
loaded before it starts, through `NODE_OPTIONS` (`--import`, from Node 18.18 and 20.6) and `BUN_OPTIONS`, after any
options the app sets itself. A server Vercel leaves `api/` to (a plain `server.js`, Remix, React Router) keeps it,
and so does an app with a Procfile, with `api/` named on the deploy as not run.

### Procfiles and Dockerfiles

A repository whose Procfile has a `web:` line is an app: the agent starts it with a `PORT` once it is built,
the deploy goes live only when it listens there, and the router passes it every request its files do not
answer. A `release:` line (migrations, say) runs after the build; if it fails, the deploy does not go live. It runs
once for each deployment, where it is first built: a server that builds the deployment again (a move, a rollback)
does not run it, so a file it writes beside the app is not there; write files in the build command. A process that
crashes is started again at once, then after 10s, 20s, 40s and up to five minutes while it keeps
crashing; a minute up and it is forgiven. One stopped for going over its memory says so in the app's log, with the
limit it was held to, and so does something it started that was stopped while it ran on, at most once a minute. Each process runs in a container of its own (runc, decision 0047): it sees the system's
programs, its language runtime and its own build, read-only but for the build, and nothing else of the server (not
the agent's token, not another app), as `nobody` or the build's owner, held to its memory (512 MB in production,
256 MB for a preview, unless the project says another amount: see [Memory](#memory)), a core (half for a preview) and 1024 processes (256): in a cgroup of its own, under `/weft`
when the agent is root, and beside the agent in the cgroup systemd hands its unit when it is not (decision 0078;
systemd 254 or later: Ubuntu 24.04, Debian 13). A preview
promoted to production is raised to production's limits without a restart. Its disk is the server's, less a floor the
agent keeps free, a tenth of the space and a twentieth of the files (`WEFT_DISK_FLOOR`, decision 0185): under it, the
agent first prunes buildah's stores of the images earlier Dockerfile builds left unused and of base images no project
is built from any more (decisions 0192, 0220), then removes builds over an hour old that nothing routes or runs, then
stops the app that wrote most since it
last looked, keeping its files. Its visitors are answered 503, its deployment reads failed, saying why, and it stays
stopped, across a restart of the agent, until another deployment of it is served. Until there is room again nothing
builds or starts there, and a deploy to the server fails saying how much of its disk is free.

`WEFT_RUNTIME=gvisor` puts each process and build command under gVisor instead (`runsc` from gVisor's own repository,
decision 0107: Ubuntu 26.04's own package crashes, and the agent refuses it as it starts): the same limits and the same
network of its own, with gVisor's own kernel between the app and the server's; `WEFT_GVISOR_PLATFORM` picks its
platform, which is otherwise found as the agent starts. Under gVisor idle apps are stopped rather than snapshotted, and
an app from a Dockerfile runs only in runc for now. `WEFT_RUNTIME=processes` runs plain processes of the agent's user
instead, as an agent with no runc does, and says so as it starts. An app's `PORT` is in 20000-29999, which the install
closes to everyone but the server itself (nftables, decision 0076): an app that listens on every address is still
reached only through the router, with its sign-in, firewall and rate limits.

A repository with a Dockerfile, and no `platform.json`, `vercel.json` or Procfile, is built into an image on its
server and runs as that image says (decision 0077). The agent builds it with buildah, as the `weft` user with no
daemon, with the project's build variables as build arguments (only the `ARG`s it declares see them), keeping the
layers and cache mounts (`RUN --mount=type=cache`) for the next build, production's and previews' apart and no other
project's; the build log shows each step. The build has a network of its own: it reaches the internet and your DNS, and
neither the server's own loopback nor its cloud's metadata service, whatever `ADD` or `RUN --network=host` asks for. Of
the server's files it finds the programs, read-only, whatever a mount asks for. It is stopped past its time, its memory
or 4,096 processes. The image runs in runc on its own filesystem, with its own
entrypoint, command, variables and working directory, in a network of its own that pasta joins to the server's: the
router reaches it on its Weft port, forwarded to the lowest port the image exposes (else 8080), which `PORT` says
too, so an app that listens on a port of its own works. It sees none of the server's folders and none of the agent's
settings, cannot reach the server's own loopback, and runs as the container's root, which is `weft`, or `nobody`
where the agent is root, never root on the server. The install puts in buildah, passt and uidmap, and gives `weft`
subordinate ids so a Dockerfile's `RUN chown` works.

### Memory

An app gets 512 MB of memory in production and 256 MB for each preview, until its project says another amount (decision
0257): `weft projects update shop --memory-production 128 --memory-previews 128`, whole megabytes from 128 to 65536, or
`default` to go back; `memory_production` and `memory_previews` in the API and in MCP's `update_project`. It holds from
the next deploy of production, and of a preview. `weft projects get shop` says what each has, and what its next deploy
gets where that differs: "Memory: production 128 MB from its next deploy (512 MB now), previews 256 MB". A rollback and a
promoted preview get what production has.

Two things follow from the amount. It is **set aside** on the app's server, which takes no more apps than it has memory
for, so a tiny app at 128 MB leaves room for others. And each of the app's processes is **held to it**: one that goes over
is stopped, says so in its log and is started again. An app with workers sets it aside once, however many processes it
runs, and a busy app gets another replica only where the server has that much left. More is set aside as the deploy starts,
less only once it is live, so the version that runs never loses memory to a deploy that fails.

For 24 hours after an app went over, `weft deployments list shop` says so under its deployment, with when, how often, and
the command that gives it more: "went over its 128 MB of memory 4 minutes ago and was started again (3 times in the last
24 hours)". For production that is `weft projects update shop --memory-production <MB>`, then `weft deploy shop`; for a
preview `--memory-previews <MB>`, then `weft deploy shop --branch feature/login`. The new amount holds from that deploy.
The line names no deploy that would put other code in production's place, as `weft deploy shop` does where production serves
a promoted preview, a folder, or a branch that was the production branch. For a folder it says `--folder <folder>`, and for
the others their own commit, to deploy with `--branch` and `--commit` and then promote. Under a build that production has
left it gives the setting alone, for production's next deploys.

A plain Node server or an Express app runs well in 128 MB. **Next.js needs 256 MB or more**: at 128 a small app was stopped
with 16 visitors at once.

Where the app's server has no room for a larger amount, its next deploy waits, and the version that runs goes on
answering: the app moves to another of your servers that has room, or a server is added in your cloud account
([Scaling](#scaling)), and the deploy goes live there. Where neither can be, `weft deployments list` says why and what
helps. An amount that no server could hold is refused as you set it, and nothing is changed: "8192 MB is more than any of
your servers has (the largest, srv_2, has 3900 MB)". The size of the servers Weft makes in your cloud account counts too.

A server whose agent is from before this setting holds every app to 512 MB in production and 256 MB for a preview,
whatever its project says, and `weft projects get` names it: "production 512 MB: srv_1's agent is from before memory
settings. Update it, then deploy". A busy production may be served from such a server beside its own: set below 512 MB, it
still has 512 there, and the same line says so: "production 128 MB: srv_2 serves it at 512 MB, as its agent is from
before memory settings. Update it, then deploy".

### Moving from Vercel

Moving from Vercel: `VERCEL_TOKEN=... weft import vercel <project>` makes a Weft project
with the Vercel project's repository and root directory, sets its variables for production and previews, and
adds its custom domains (decision 0015). The build settings made on Vercel's dashboard (install command, build
command, output directory, development command) become the project's own (decision 0098). What cannot carry over is
listed with what to do instead: values Vercel keeps sensitive, development-only variables, `*.vercel.app` addresses,
and the framework named on Vercel's dashboard, which Weft detects from the repository or reads from `vercel.json`. It
ends with the switch from Vercel, step by step: deploy production first where it runs nowhere yet, then each domain
with where DNS points it now (Vercel, by its own names and addresses) and the record to make in its place, at the
domain's own DNS provider, which Weft never changes; the answer (`switch` in `--json`, MCP and the dashboard) carries
each domain with its record and status. The token is used for that import and never kept. To reach
Vercel's API elsewhere, set `WEFT_VERCEL_API_URL`; the e2e stack points it at a stand-in (`tools/e2e/vercel.mjs`).

## Environment variables

Configuration and secrets are environment variables, set for production, previews or both, kept encrypted,
and given to builds and apps (decision 0006):

```sh
weft env set hello DATABASE_URL postgres://...     # or pipe the value in, out of shell history
weft env set hello DATABASE_URL x --dry-run        # what it would replace and deploy again; nothing changes
weft env set hello SIGNING_KEY "-----BEGIN ..."    # a value may start with a dash; no error prints it back
weft env set hello DATABASE_URL "" --environment production --only   # keep production's value, remove previews'
weft env list hello                                # names and environments, never values
weft env pull hello --environment preview > .env   # for Next.js, Vite or a shell to read
```

With an empty value, each environment named keeps the value it has, and one that has none takes the other's (a token held
to previews is refused production's). `--only` takes the variable away from the environment not named, as unticking it
in the dashboard's Edit does.

A deploy keeps the values it was built with, so `env set` and `env unset` deploy again what each environment they
touch runs, at the same commit (decision 0109): production, and the preview of each branch deployed in the last 14
days. The change is live once those builds are. While production is rolled back, the deployment it serves is built
again with the new values, and waits for a promote as every deploy does then. A deployment made from a folder, or
production on a branch it no longer has, is left as it is, and the answer says so and what to deploy. Add
`--no-redeploy` to change the variable only and let it wait for the next deploy.

A `vercel.json` or `platform.json` may also name variables in plain text, as Vercel's legacy keys do, and they are
split as Vercel splits them: `build.env` is the build's, and the top-level `env` the running app's, with its crons'
commands, `weft run` and `weft dev`, never the other way round. The project's own variables win over both
(decision 0144).

One variable is Weft's own: `WEFT_X_PIXEL_ID` names the project's X (Twitter) pixel, and a build given it puts X's
base snippet before the `</head>` of every page the build leaves, so the site's repository never holds the snippet
(decision 2578). Set it for production alone and previews carry nothing. Pages an app renders as they are asked
for are not a build's to put it in — an app adds the snippet to its own templates — and a site whose headers set a
strict Content-Security-Policy must allow `static.ads-twitter.com` and `analytics.twitter.com`, or its visitors'
browsers block the pixel though it stands in the page.

Every build also sees the variables Vercel gives its builds, which frameworks made for Vercel read: `VERCEL=1`,
`CI=1`, `VERCEL_ENV` and `VERCEL_TARGET_ENV` (`production` or `preview`), `VERCEL_GIT_PROVIDER`, `VERCEL_GIT_REPO_OWNER`,
`VERCEL_GIT_REPO_SLUG`, `VERCEL_GIT_COMMIT_REF` (the branch) and `VERCEL_GIT_COMMIT_SHA` (none for a deploy from a
folder). A variable the project or its deploy file sets wins, so `weft env set shop CI 0` builds with `CI=0`
(decision 0138). A Nitro or Nuxt build sees all but `VERCEL` and `VERCEL_ENV`, so it builds the server Weft runs. With `CI=1` a lockfile out of step with `package.json` fails pnpm's and Yarn's install, as it does on
Vercel. Builds also see where the deploy is reached and which it is: `VERCEL_URL` and `VERCEL_BRANCH_URL` (the
branch's own address, `<branch>--<project>-<scope>.<previews domain>`; both production's for a preview you promoted),
`VERCEL_PROJECT_PRODUCTION_URL` (the shortest of the project's custom domains, or else its name on the platform's domain), `VERCEL_PROJECT_ID` and `VERCEL_DEPLOYMENT_ID`;
the `ignoreCommand` also gets `VERCEL_GIT_PREVIOUS_SHA`, the commit the branch last went live with. The running app,
its crons' commands and `weft run` see all of these but `CI` and the previous commit, so Next.js names the deploy's
own address in its Open Graph images and Auth.js trusts the host it is reached at; an app from a Dockerfile sees none
of them (decision 0139). A framework's build sees them under the prefix its client code reads, as Vercel copies them:
`NEXT_PUBLIC_VERCEL_URL`, `NEXT_PUBLIC_VERCEL_ENV` and the rest for Next.js, `VITE_` for Vite, `PUBLIC_` for Astro,
`GATSBY_`, `REACT_APP_` and `NUXT_ENV_` for theirs (none for SvelteKit, Remix or React Router), never over a variable
the project sets (decision 0140). Builds, the `ignoreCommand` and the running app are also told what the commit says
and who made it: `VERCEL_GIT_COMMIT_MESSAGE` (its whole message, cut at 2048 bytes as Vercel cuts it) and
`VERCEL_GIT_COMMIT_AUTHOR_NAME`, so `echo "$VERCEL_GIT_COMMIT_MESSAGE" | grep -qF '[skip deploy]'` as the
`ignoreCommand` skips the push whose commit asks (decision 0141). A deploy GitHub pushed is told what GitHub says of it:
`VERCEL_GIT_REPO_ID`, the repository's id on GitHub, `VERCEL_GIT_COMMIT_AUTHOR_LOGIN`, the login of the commit's
author where GitHub knows the commit's email as an account's, and `VERCEL_GIT_PULL_REQUEST_ID`, the pull request open
from the branch when it was pushed, or empty where none was. A deploy of the same commit made otherwise, as a change to
a variable makes one, keeps them; any other deploy keeps only the repository's id (decision 0142).

## Domains and HTTPS

Production also answers on custom domains: `weft domains add hello www.example.com` says the
record to make at the domain's DNS provider (decision 0064), and `weft domains list hello` says where each domain
stands as a visitor finds it (decision 0098): waiting for its record, pointing somewhere else (Vercel, say), pointing
here with its certificate not served yet, live, or through Cloudflare (see [Firewall and rate limits](#firewall-and-rate-limits)). The control plane asks DNS as a visitor's machine does (the first
nameserver in `/etc/resolv.conf`, or `WEFT_DOMAIN_RESOLVER`, such as `1.1.1.1:53`), then asks HTTPS of production's
own address with the domain's name (port 443, or `WEFT_DOMAIN_HTTPS_PORT`), never of an address the domain's owner
chose. A domain belongs to one project, and the platform's own domains are never a project's to claim. A project has a
hundred at most.

A domain one of your team's projects has is moved by removing it there first. When a project of another team has
added your domain, adding it is refused with the record that proves it is yours: TXT at `_weft.<domain>`, holding
`weft-verify=` and a value made for your team and that domain alone. Make it at the domain's DNS provider and add the
domain again: it moves to your project, and the team it left reads in its activity log that it moved, never to whom
(decision 0182). While DNS gives no answer, the domain stays where it is.

An installed server's router serves HTTPS on port 443 (`WEFT_ROUTER_TLS_LISTEN`) with certificates it gets
itself from Let's Encrypt, answering the HTTP-01 challenge on port 80, for every host whose build it has; it
renews them 30 days before they run out, and sends plain HTTP to HTTPS once a host has one (decision 0018). A domain
whose DNS still leads to another server is asked for within half a minute of it leading here, and once an hour until then
(decision 0210); `weft servers diagnose` says what each host waits for. Every
answer over HTTPS tells the browser to come back to that name over HTTPS alone for two years,
`Strict-Transport-Security: max-age=63072000`, as Vercel does, unless the deploy's `headers` or the app set the header
themselves: that is how a project adds `includeSubDomains; preload`, or `max-age=0` to have browsers forget it
(decision 0183).
`WEFT_ACME_DIRECTORY` points it at another ACME authority. Names reserved for tests and local networks
(`.localhost`, `.test` and the like) stay on plain HTTP, unless `WEFT_ACME_ROOT` names a test authority's root,
which issues for them. Where the routing table offers the previews wildcard ([self-hosting](self-hosting.md#dns)), the router first asks for
`*.<previews domain>`, handing its DNS-01 value to its agent, which has the control plane publish it; every preview
is then served with that one certificate from its first request. Until it has one, or once the authority refuses it
(Let's Encrypt issues five a week for the same names), each preview gets its own by HTTP-01 and the wildcard is
asked for again an hour later (decision 0101).

## Previews and who may open them

Previews are closed to anyone the router cannot identify. With GitHub sign-in on, a browser opening a preview
is sent to sign in, and the router lets in the team's members (decision 0014): it checks each request itself,
from a grant the control plane signed for that preview and that browser, and the members in its latest routing
table, so removing a member closes their previews within seconds. CI and coding agents open previews with a
bypass token (decision 0009): `weft bypass create hello` prints one, once; send it in the
`x-weft-protection-bypass` header of requests to the preview, and nowhere else. For a browser, send it once with
`x-weft-set-bypass-cookie: true` and open pages with the cookie that comes back (Playwright: one
`context.request.get` with both headers); never set it in Playwright's `extraHTTPHeaders`, which send it to every
host a page loads from. A project has a hundred at most: a script that makes one for each run revokes it at its end
(`weft bypass revoke`). Set `WEFT_ROUTER_SCHEME=https` on a router behind TLS: a control plane reached over HTTPS
signs nobody in to a preview served over plain HTTP, except on `localhost` and names under it.

Each project says who else may open its previews (decision 0019): `weft access allow shop org:acme` (or
`team:acme/design`, `user:octocat`), `weft access deny shop team-members`, and `weft access protect-production
shop on` to ask for sign-in on production and its custom domains too. `user:octocat` is the GitHub account that first
signs in under that login, so nobody who takes the login later is let in. `weft access show shop` shows the policy;
routers check it on every request. For a reviewer without GitHub, `weft access allow shop share-links` and then
`weft share shop --branch feature/login --days 3` prints a link to that preview that stops working when it runs
out; denying `share-links` stops every link at once (decision 0020). `weft share` names the new link's id;
`weft share-links list shop` shows each link that has not run out (its branch, who made it, until when, and who
revoked it), the project's logs name the link each visitor came in by, and `weft share-links revoke shop shl_…` stops
that one alone, within seconds, in browsers that already opened it too (decision 0186). What they have open is closed
with it: a WebSocket, a stream of events, or any answer still arriving that gave no length. A project has 750 share
links at most, and each counts until a day after it runs out, revoked or not: revoking one makes no room, and one made
for fewer days makes room sooner. One more is refused, saying from when the next can be made. In the dashboard, Manage
beside Share links on the project's Access tab lists the same links, revokes one once its id is typed, and makes new
ones.

A preview you no longer need goes with `weft previews remove shop feature/login` (MCP `remove_preview`), or "Remove
preview" on its row of the project's Deployments tab: within seconds its address answers 404 and its server runs nothing
of it, frozen or not. Its deployments stay in `weft deployments list shop`, as removed and by whom, with their build
logs, and the comment on its pull request says that it was removed. What production serves or can be rolled back to is
never touched; the command names each such deployment. The project's production branch has no preview to remove. Whoever
may deploy the branch may remove its preview, an agent token that reaches the project's previews too, and the next push
or deploy of the branch brings it back at the same address (decision 0258). Its server deletes its builds within a quarter
of an hour, with their variables, logs and snapshots there, and has the disk back; a server that is offline does so once it
is online again. The build of a deployment production serves or can be rolled back to stays until it no longer can be
(decision 1000).

The app is told who opened it (decision 0059). A request the router let in by GitHub sign-in reaches the app with
`x-weft-identity`, a JWT naming the person (`login`, `sub` `github:<login>`) for that host for a minute, signed with
EdDSA by a key of the server's own; every app process is given its public half as a JWK in `WEFT_IDENTITY_KEY`, so
with `jose`: `jwtVerify(header, await importJWK(JSON.parse(process.env.WEFT_IDENTITY_KEY)), { issuer: "weft",
audience: host })`. A share link, a bypass token or a production that asks nobody names nobody, and the header a
visitor sends is dropped on every request, so the one an app reads is its server's or none. In a build that leaves
`.vercel/output`, its functions are told, its middleware is not, and a prerendered page, kept for everyone, only
where its `allowHeader` lists `x-weft-identity`. Who was let in and who was not is in the project's logs from the
process `access`, a line a minute for each person or credential and address (`allowed octocat (GitHub) from
203.0.113.9 at feature-login--shop-r7yy2576.preview.example.com: 14 requests`), and never a path: `weft logs shop`,
its MCP tool and the dashboard show them with the app's own lines.

What else a request says of its visitor is the router's word too. The address that asked is in `x-forwarded-for`,
`x-real-ip` and `x-vercel-forwarded-for`, the host, scheme and port in `x-forwarded-host`, `x-forwarded-proto` and
`x-forwarded-port`, each in place of whatever the visitor wrote there. Headers only a platform or a proxy would say
reach your app from nobody else: Vercel's (`x-vercel-ip-country` and the rest, which Weft does not set, as it does not
know where an address is), Next.js's own `x-middleware-*`, `forwarded`, any other `x-forwarded-*` unless a proxy the
server trusts sent it (`WEFT_TRUSTED_PROXIES`), and Cloudflare's `cf-*` unless Cloudflare did. Nor does a build's route
or middleware ever see a bypass token, a share link or a visitor's sign-in. A connection switches to a WebSocket and to
no other protocol, and a request that names no host, or two, is refused with a 400.

## Freezing idle apps

A preview nobody has opened for 15 minutes is frozen, so one small server holds many; production stays on
(decision 0017). The next request for it, once its sign-in or bypass check has passed, is held while the agent
starts it again, and then answered; a browser waiting more than 2 s is shown a page saying it is waking, which
reloads itself. Set `WEFT_FREEZE_PREVIEWS_AFTER` on the control plane (minutes, or `never`) to change it for every
project. Each project can say otherwise for its previews and for production (decision 0051):
`weft projects update shop --freeze-previews never --freeze-production 30` keeps its previews on and lets
production freeze after 30 idle minutes (`default` goes back to the platform's); `weft projects get shop` says
what holds, and so does the "Freezes" line on the project's Settings tab in the dashboard, which changes it too. Production's build freezes as production does, at its branch's preview name too, and an app with a
cron is woken by it like any request. The router asks the agent beside it over `<data>/agent.sock`.
`weft deployments list` says which of a project's deployments run, are idle (with when they freeze: "idle for 10
minutes: freezes in 5 unless someone opens it"), frozen ("frozen: the next visit wakes it") or waking, as the server
serving each said in the last three minutes (decision 0097); so do `--json`, MCP (`app` on each deployment) and
each deployment's row in the dashboard.

A frozen app keeps what it had in memory where its container can be snapshotted (decisions 0052 and 0132), which
takes root with the capabilities CRIU needs, and CRIU (`apt install criu` from Ubuntu 26.04; CRIU's PPA on 24.04).
On a server Weft installs, the agent is not root: its apps run in Weft's runtime service, a service of root's beside
it that only the agent's user may ask, and the install puts CRIU in: from the system's archive, or on Ubuntu 24.04,
whose archive has none, from CRIU's own PPA, trusted by its key alone and for CRIU alone (decision 0168). An agent run
as root snapshots its apps itself. Freezing then checkpoints each process a wake would start, into
`/var/lib/weft-runtime/snapshots/` (or `<data>/snapshots/` for an agent that is root), readable by root alone, and
the request that wakes it is answered by the same process, restored where it was (0.14 s for a Node
app in `docs/e2e.md`, flow 31). Anywhere else, and whenever a snapshot cannot be taken or restored, frozen means stopped and a wake
starts the app afresh, with a line in its project's logs saying why. The agent says which as it starts.

## Logs, metrics and uptime

What every process prints is in one stream, with variables' values redacted (decision 0008), builds included as
they run: `weft logs hello --follow`, or the `get_logs` MCP tool. Each build's output is also
kept with its deployment, the newest 2,000 lines of each of a project's 50 newest builds (decision 0053):
`weft deployments logs hello <id>`, `get_build_log`, or "Build output" on the deployment's row in
the dashboard, which follows a build while it runs.

The control plane keeps a project's newest 5,000 lines and each build's 2,000; its servers keep all of them, 14 days
and 256 MB a project on each (decision 0085). Lines an app prints faster than they are sent, or while the control
plane is away, wait on the server, 256 MB of them for each process: past that the oldest go, and a line in the log
says how much. `weft logs shop --whole` reads every line from each server that routes one of the project's apps,
through a link the control plane signs for five minutes, and prints them merged by time, so `| grep` works as on one
machine; what waits its turn is kept in your machine's temporary folder until the command ends; `--json` prints the
links, MCP's `get_whole_log` gives them to agents, and the dashboard's Logs tab opens them in a tab of their own. Each
server's router answers its own part, at `/.weft/logs?grant=…` on a host it routes, to that link alone. Where a
server's names do not resolve to it yet, `WEFT_LINKS_VIA=http://203.0.113.9:8080` has the CLI read each link through
that address, with the link's host as its `Host`.

What each app did is counted by the minute where it runs (decision 0054): the router counts every request by how
it was answered, how long the answer took and the bytes it sent, the agent adds the CPU and memory the app's
processes used and sends each minute as it goes, and the control plane keeps a day of them:
`weft metrics hello` (the last hour; `--minutes`, `--deployment <id>`, `--json`), the
`get_metrics` MCP tool, or the project's Metrics tab in the dashboard, which charts the last hour, six hours or day.
Each says how near its memory limit an app came ("Fullest instance: production 84 of 512 MB, previews 61 of 256 MB"):
of the instances of what is routed now, the one nearest its own limit, without the files' cache the kernel can take
back. Where a server's runtime cannot tell, it is left out.
Each server's router keeps more, two weeks of it (decision 0099): its requests by the minute with their latencies, the
routes they were for (with ids made `:id`, never a query) and each minute's five slowest requests.
`weft metrics hello --full` reads them from each server that routes one of the project's apps, through a link the
control plane signs for five minutes, adds them up and prints the period's totals, its busiest routes and its slowest
requests (`--minutes` up to 20160; `--json` prints the links and what they answered); MCP's `get_full_metrics` gives
agents the links. Each router answers its own part at `/.weft/metrics?grant=…&minutes=N`, as JSON any page may read:
the Metrics tab reads them from the browser for the last 7 or 14 days, and for the busiest routes and slowest
requests below its charts.

Each production is checked from outside once a minute, as a visitor reaches it (decision 0055): an answer under
500 is up, and two checks in a row without one are down. Going down and coming back are each written once to the
team's activity log (`weft activity`). `weft uptime hello` (or the `get_uptime` MCP tool) says
whether production is up and since when, the share of the last day's checks it answered, its outages of the last
30 days and the last hour's checks. A frozen production is answered for by its router and not woken. A control
plane that shares a machine or a private network with its servers sends every check to one address instead:
`WEFT_UPTIME_VIA=http://127.0.0.1:8080`.

Alerts reach a team by email once the control plane has an SMTP relay ([self-hosting](self-hosting.md#alerts-by-email)):
`weft alerts add ops@example.com`, or the Team page's Alerts tab, and the address is used once someone presses Confirm in
the mail sent there (named again, it is mailed another every ten minutes at most, and four a day). Without a relay,
alerts are in the activity log (`weft activity`).

## Commands, crons, jobs and files

A command runs once against an app as it is deployed (decision 0083): `weft run shop "npx prisma migrate deploy"`
runs it on the server that runs production (or the deployment `--deployment` names), in a container that sees a
throwaway copy of its build and nothing else of the server (for an app built from its Dockerfile, a copy of its image,
run by the image's own shell in its working directory), with the variables the app was built with, prints what it
prints, and exits with its exit code. What it changes on disk goes with the copy; what it changes in a database
stays. It is tried once: a server that goes quiet while it runs fails it rather than run it twice. `--detach` starts
it and `weft runs get shop <id>` reads it; its lines are in `weft logs shop` as `run:<id>`, redacted; MCP's
`run_command` and `get_run` do the same for agents.

A `vercel.json`'s crons run as Vercel's do: at each time the schedule names (UTC), the agent on the server
running production calls the cron's path with a GET through its router, as `vercel-cron/1.0`, with
`Authorization: Bearer <CRON_SECRET>` when the project sets `CRON_SECRET`. Previews never run crons. A
schedule missed while the server was down runs once when it is back; each call's answer is in the logs, from
`cron` (decision 0012). The agent reaches its router at `WEFT_ROUTER_URL` (default `http://127.0.0.1:8080`).

A cron can run a command instead, as Heroku's one-off dynos do: `{ "command": "node scripts/nightly.js",
"schedule": "0 3 * * *" }` in `platform.json`'s `crons`, or a Procfile line whose process name starts with `cron`
and whose command starts with the schedule, as Piku reads one: `cron-nightly: 0 3 * * * node scripts/nightly.js`
(a `cron` process with no schedule in front stays a worker). At its time the same agent runs it once, as `weft run`
does: in a throwaway copy of production's build, in a container of its own, with production's variables, held to a
build's time limit. What it prints, and how it ended (`exited with code 0 after 2 s`), are in the logs from `cron`;
one whose last run is still going is skipped, saying so (decision 0095).

Background jobs go the same way. `weft jobs enqueue shop --path /api/email --payload '{"to":"ada"}'`, or the app
itself with its `WEFT_TOKEN`, queues one in the control plane; the agent of the server running production claims it
the moment it is due and POSTs the payload to that path through its router, as `weft-jobs/1.0` with
`Authorization: Bearer <WEFT_TOKEN>`, so the app knows the call is Weft's. Anything but a 2xx within 300 seconds is
tried again after 10 seconds, a minute, 5 minutes, 30 minutes and 2 hours, up to the job's attempts (5 unless it
says), then the job is dead. While nothing of the app is live, or it is stopped, its jobs wait with all their attempts
and are delivered once it is live. Each delivery is in the logs, from `job`, and `weft jobs list`, or the project's Jobs
tab in the dashboard once it has queued one, shows where each job stands (decision 0057).

Blobs are a project's files in the team's own bucket, under `blobs/<project id>/`: uploads, exports, avatars.
`weft blobs put shop --file avatar.png --path avatars/ada.png` and `weft blobs get shop --path avatars/ada.png --out
copy.png` move the bytes straight between this machine and the bucket, by a URL the control plane signs for that one
file (a PUT for 15 minutes, a GET for an hour unless `--expires` says between a second and 7 days), so no file passes
through Weft. Each moves a file of 5 GiB at most, S3's own limit for one piece, and says so of a larger one before any of
it is sent or fetched. `weft blobs url` prints such a URL for a browser or a colleague, and `weft blobs list` and `rm` list and
remove. Paths are letters, digits, `.`, `_`, `-` and `=`, in parts separated by `/`. The app does the same with its
`WEFT_TOKEN`, production's alone: a preview runs any branch's code, so its key cannot reach production's files. A team
with no bucket is told to connect one (decision 0058).

### From your app's code

`@weftsh/app` does the same from the app's own code, in Node 18 or later, Bun or Deno, with the key the app already has
(decision 0105):

```js
import { blobs, jobs } from "@weftsh/app";

await blobs.put("avatars/ada.png", bytes, { contentType: "image/png" });
const file = await blobs.get("avatars/ada.png"); // the bucket's Response, or null when there is no file
const link = await blobs.url("avatars/ada.png", { expires: 300 });
await jobs.enqueue("/api/email", { to: "ada@example.com" }, { delay: 60 });
```

It reads `WEFT_TOKEN`, `WEFT_API_URL` and `WEFT_PROJECT` when called, has no dependencies, and sends a file's bytes
to the bucket by its signed URL alone, never with the key. In the route a job is POSTed to, `jobs.isFromWeft(request)`
says whether the call carries the app's own key; answer anything else 401. A refusal throws a `WeftError` with the
API's status, code and words. `weft({ token, apiUrl, project })` gives the same for another project, or for a script
outside Weft with a person's or an agent's token.

## Images

A `vercel.json` with `images` gets Vercel's image optimisation from the router (decision 0022):
`/_vercel/image?url=/photo.png&w=640&q=75` answers the deployment's own image resized to one of its `sizes`, in WebP
for browsers that take it, kept so each is made once. An image your redirects or middleware keep from a visitor is
kept from them here too. Images from the hosts its `remotePatterns` or `domains` allow are fetched once per deploy
and optimised the same way, never from a private or local address whatever the patterns say (decision 0026).
A server makes a few images at a time, so a rush of them never takes its apps' processors or memory: past ten
seconds' wait, your own image is sent as large as it is, and one from another host is answered `503` for the browser
to ask again. It keeps a gigabyte of them, the oldest let go first.

## Firewall and rate limits

Each project has a firewall at the router (decision 0056): `weft firewall block shop 203.0.113.0/24` refuses a
range, `weft firewall allow shop 198.51.100.0/24` lets in that range alone (a block inside it still wins), `weft
firewall limit shop 100 --per 60` holds each address to 100 requests a minute (`off` to stop), `weft firewall
remove shop <range>` takes a rule away and `weft firewall show shop` shows them. Refused addresses get 403, those
over the limit 429 with `Retry-After`, before sign-in, routes or a wake. The visitor is the connection's address;
a router behind a proxy names it with `WEFT_TRUSTED_PROXIES=10.0.0.0/8` (ranges, comma-separated) to read the
proxy's `X-Forwarded-For`. The server's own crons pass with a key the agent keeps beside the builds.

One address may also hold 8,192 connections to a server open at once, a WebSocket among them, so nobody uses up what
every visitor needs; the next is closed (decision 0204). A proxy in `WEFT_TRUSTED_PROXIES`, Cloudflare and the team's
other servers are not held to it.

Behind Cloudflare's proxy, `weft firewall cloudflare shop on` serves the project's custom domains to Cloudflare's
addresses alone (anyone else gets 403) and believes Cloudflare's `CF-Connecting-IP` about who each visitor is, so the
firewall and rate limit judge the visitor rather than Cloudflare; Weft's own names stay open, and `off` undoes it
(decision 0102); the dashboard's Access tab has the same switch, and its Domains tab offers it while a domain reads
`cloudflare` and Cloudflare is not in front yet. To put a domain behind Cloudflare: make the record Weft shows at Cloudflare with the proxy off, wait
until `weft domains list` says the domain is live (production then has its certificate), turn the proxy on with
SSL/TLS set to Full (strict), then turn Cloudflare in front on. Once proxied, the domain's status reads `cloudflare`:
Weft cannot see past Cloudflare to the record behind it, so it says whether production still serves a valid
certificate for the domain, which Full (strict) needs.

## Private networks between your apps

A team's apps reach each other only through their public addresses until their projects share a private network
(decision 0167). The projects a network holds call each other by name, at `http://<project>.internal`, in plain HTTP
and with no secret in their code: the router on the server takes each call, and lets it in only when one network
holds both projects.

```sh
weft networks create shop
weft networks add shop frontend
weft networks add shop backend              # frontend calls http://backend.internal/..., and backend frontend
weft networks list                          # the team's networks and the projects each holds
weft networks remove shop frontend          # within seconds its calls are answered 403, saying why
```

A project may be in several networks: with `admin` and `backend` in one and `frontend` and `backend` in another,
`frontend` never reaches `admin`. Production calls production, and a preview calls the same branch's preview of the
project it calls, as Vercel's Related Projects pairs them. Where that project has no preview of the branch, the call is
refused (503, naming the branch), unless `weft networks previews-reach-production shop on` lets such a preview call
its production. A call wakes a frozen app, and meets neither the firewall, the rate limits nor preview sign-in, which
judge the internet's visitors.

The app called is told who called in `x-weft-caller`, a JWT the server signs as it signs `x-weft-identity`: check it
the same way, with the key in `WEFT_IDENTITY_KEY` (see "Previews and who may open them"), and refuse anyone else. Its
`sub` is `team:<team>:project:<name>:environment:<production|preview>`, with the caller's `project`, `environment` and,
for a preview, `branch`. A visitor's own `x-weft-caller` never reaches the app. Each call, let in or refused, is in the
called project's access log (`weft logs backend`), with who called and why.

`weft access private backend on` gives a project no public address: no name in DNS, no custom domain, and the router
answers its names as it answers a name it does not serve, so only its networks reach it. `off` gives it back.

A call to an app on another of the team's servers goes from router to router over TLS, each router proving itself
with a key of its own. A server that runs apps as plain processes, without runc and pasta, gives its apps no private
network, and `weft servers diagnose` says so.

A `vercel.json` or `platform.json` whose `relatedProjects` names up to three of the team's projects, by name, Weft id
or the id one had on Vercel before `weft import vercel` brought it, gives the build and the app
`VERCEL_RELATED_PROJECTS` as Vercel does: `withRelatedProject` from `@vercel/related-projects` then finds each one's
production address, and on a preview the same branch's preview where one is ready. A private project is left out, as
it has no public address.

## Your own bucket

A team can connect its own S3-compatible bucket (AWS S3, DigitalOcean Spaces, Cloudflare R2, Backblaze B2, MinIO;
decision 0046). The control plane writes, reads and deletes a test object first and keeps nothing if one fails,
naming the permission to add; the secret is sealed and never shown again:

```sh
weft storage policy --bucket acme-weft                  # the key's least-privilege policy, to paste
AWS_SECRET_ACCESS_KEY=... weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com \
  --region eu-central-1 --bucket acme-weft --access-key-id AKIA...          # objects under weft/ unless --prefix
weft storage show                                       # the place and the key's id, never the secret
```

Each server then keeps every build it makes in the bucket, and a server that lacks one (a new disk, an app moved
to it) takes it from there instead of building again; variables stay with the control plane. A server runs, or builds
from, only what the control plane sealed for the app's own servers: anything else it finds there it leaves, says so in
the deployment's log, and builds the commit again. The apps' image and page
caches go there too, once a minute (the router's optimised images, and Next.js's optimised images, fetch cache and the
pages it renders again), and come back with the build, so an image is made once and a page rendered again before a
move is the page served after it (decision 0106). A control plane checks
only buckets at public addresses unless `WEFT_STORAGE_PRIVATE_ENDPOINTS=1` (a self-hosted one whose MinIO is on its
own network).

Within ten minutes of a preview's removal the bucket lets go of its build and of what its app cached, and a day later of
what a server was still sending then. What production serves or can be rolled back to stays until it no longer is, as do
the project's blobs and what its next build starts from. Connect a key that may delete, as the policy above lets it: a bucket
that refuses is asked again every ten minutes. A bucket you disconnect keeps what is in it (decision 0258).

Each server watches its own calls to the bucket. When one stops answering it (a permission the key lacks, a network
that cannot reach it), the server keeps serving from its own disk, holds its builds there to send later, and says so:
`weft storage show`, the Servers page and `weft servers diagnose` read "Degraded" and name each server, since when and
why (decision 0169). The server tries the bucket again once a minute, so the notice goes within about 80 seconds of
it answering again.

## Tokens, the API and coding agents

A browser signed in with GitHub uses the API with its session, as the dashboard does (decision 0042): a member's
session acts for their team, a change it asks for must come from the control plane's own pages (another site's
is refused with 403), it is not given variables' values or a server's install script, and may not make a token, run a
command or add a member (`weft env pull`, `weft servers install-script`, `weft tokens create`, `weft run` and `weft members
add` do, with a token; the Team page adds a member once GitHub has confirmed who asks), and `POST /v1/auth/sign-out`
ends it everywhere. Point `WEFT_DASHBOARD_DIR` at the
dashboard's built files (`pnpm --dir web/dashboard build` makes `web/dashboard/out`) and the control plane serves
them at every path the API does not answer: a member signs in with GitHub and sees and makes their team's
projects, through the same operations as the CLI and MCP. Someone signed in but on no team is told who can add
them, or, where sign-up is open and a team has asked them, asked whether to join it.

A coding agent gets a token of its own, which reaches one project, its previews only unless you say production
too, for 30 days unless you say otherwise (decision 0030): `weft tokens create --name claude --project shop`
prints it once (`--reach production`, `--days 7`). With it the agent can deploy branches, read logs, set preview
variables and make preview bypass tokens; deploying the production branch, rolling back or touching another
project is refused with exit code 4. `weft tokens list` shows what each token reaches and until when, `weft
tokens revoke <id>` stops one at once, and `weft activity` names the agent token behind every change, and behind
every request refused, with why (once a minute for each token and operation, five in all; decision 0190).

Any write can be sent again safely with an idempotency key (decision 0031): `weft deploy shop --idempotency-key
deploy-42` run twice deploys once and answers the same both times; MCP tools take `idempotency_key`, and the API
reads the `Idempotency-Key` header. A different request under a used key is refused, and keys last a day.

Coding agents get the same operations as MCP tools, two ways (decision 0161). The control plane serves them at
`/v1/mcp`: `claude mcp add --transport http weft https://<control plane>/v1/mcp` in Claude Code, or the same address in
any MCP client that speaks HTTP. The first time it connects, the client opens your browser on the control plane, you
sign in with GitHub if you have not, and a page asks whether that program, by the name it gave and the port on your
computer it listens on, may be let in, and to do what: read every project, read those you tick, or do everything you
can. For everything you can, GitHub then asks which account you are, and only yours lets it in; reading takes no more than
the one click. Allow it and the client is handed a token of its own for 90 days, listed with your other tokens by the client's
name and what it may do, which stops working the moment you leave the team or revoke it; `weft activity` says when you
let it in, and names it beside you in every change it makes. For an agent that deploys one project, make an agent token
(`weft tokens create`) and have the client send it instead, as a client that cannot sign in does (CI, say):
`Authorization: Bearer <token>`.

Claude on the web connects the same way (decision 0241): add a custom connector with the address
`https://mcp.weft.sh/v1/mcp`, or your own control plane's `/v1/mcp` over HTTPS. The page then says that claude.ai asks,
and has reading chosen already. A client that reads sees your projects, deployments, build logs, logs, metrics and uptime.
It is offered no tool that changes anything, is refused every other call, and is never shown a variable, not even its name.

ChatGPT connects with the same address, `https://mcp.weft.sh/v1/mcp`: add it in ChatGPT as a connector that signs in with
OAuth. The page says that chatgpt.com asks. ChatGPT only reads, every project or those you tick: nobody can let it do more,
so to deploy, set a variable or change your plan, use the dashboard, `weft`, or a client that can be let do everything.

A client that speaks MCP's newest revision (2026-07-28) gets more at the same address (decision 0238). Where it can put
a question to you, it asks before a call that cannot be taken back, such as deleting a project, and shows what the call
was given. A secret the call leaves out, a variable's value for one, is asked for on the dashboard and not in the chat.
`deploy` and `run_command` can answer with a task the client asks after while the build or the command goes on, and a
chat that shows MCP Apps can show your deployments and your servers. The questions are a help to you and hold no agent
back, as its client answers them in your name: what an agent may do is its token's.

Or run `weft mcp` as a stdio MCP server, with
`WEFT_API_URL` and `WEFT_TOKEN` in its environment, for a client that starts commands. The agent skill in
`skills/weft/SKILL.md` (copy the folder into `.claude/skills/` in a project, or `~/.claude/skills/`) teaches
an agent the loop: deploy a branch, wait for it, read why it failed, fix, redeploy, and test the preview with
a bypass token. Its tests fail if it shows a command the CLI does not take or a tool `weft mcp` does not
serve.

Anything else can use the HTTP API itself. Every control plane serves its OpenAPI 3.1 document at
`/v1/openapi.json`, to anyone, and `docs/openapi.json` in the repository is the same document: each operation's
path, what it takes, what it answers, what a token needs for it, and its `weft` command and MCP tool. Generate a
client from it, or read it to see what a call returns. A refusal is always `{"code": ..., "message": ...}`.

Every command takes `--json`, and exit codes say what happened: 0 success, 2 usage, 3 invalid input,
4 unauthorized, 5 not found, 6 conflict, 7 control plane unreachable, 8 the team's plan is needed,
9 held back: the team's allowance for the day is spent, or more calls than the control plane takes a minute were sent
(it says how long to wait).
