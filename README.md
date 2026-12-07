# Weft Deploy

Vercel simplicity on your own servers. [weft.sh](https://weft.sh)

Weft Deploy is an app platform that runs on servers you bring: any Linux box you can reach over SSH, with storage in
your own S3-compatible bucket (or local disk). Sign in with GitHub, connect a server, pick a repo, get a URL.
Every branch gets a preview protected by GitHub sign-in. Idle apps freeze to storage and wake on the next
request, so one small server holds many projects.

> **Status: pre-alpha.** A deploy is built on your server and served by its router, over HTTPS with
> certificates it gets itself, each app in a container, and its names in DNS. Idle previews freeze and wake (from a
> snapshot of their memory where the server allows it), apps get more replicas as traffic grows, and move between
> your servers as one drains.

## How it fits together

Two Rust binaries do the work:

- **The control plane** holds accounts, projects, deployments and domains. It never runs your code. If it goes
  down, deploys pause and every app keeps serving.
- **The agent** runs on each of your servers and dials out to the control plane. It builds your apps, runs them
  in containers (functions in isolates), routes and authenticates traffic, issues certificates, and freezes
  idle apps to your bucket.

SSH is used once to install the agent, then only for OS upgrades and break-glass.

## Roadmap

| Phase | What ships | Gate to move on |
| --- | --- | --- |
| 0. Spikes | Checkpoint/restore on small servers, SSH install and outbound agent, isolate functions, TLA+ models | Wake p95 under 2 s, or a spin-down fallback chosen |
| 1. Core deploy | Control plane, SSH connector, agent, router, domains and TLS, CLI, GitHub App, builds on your servers | Server connected to a live URL in under 5 minutes |
| 2. Previews and lifecycle | Zero-trust previews, freeze and wake, rollback, streaming logs, dashboard, MCP server, bring-your-own S3 | Every v1 user promise passes |
| 3. Hosted beta | Per-server billing, managed DNS, signed staged agent updates, autoscaling on DigitalOcean, Hetzner and Vultr | 30 days on staging with chaos runs passing |
| 4. GA | External pentest, upgrade tests, docs | GA gates met |

## Try it

The `weft` command installs from a release on Linux or macOS, x86-64 or arm64, checked against the release's
`SHA256SUMS` and put in `/usr/local/bin`, or `~/.local/bin` (decision 0060):

```sh
curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/install.sh | sh
```

To self-host, run one command on a fresh Ubuntu or Debian server with systemd:

```sh
curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/self-host.sh | sudo bash
```

It installs the control plane with Postgres (or uses the database `WEFT_DATABASE_URL` names), makes the operator's
token (kept in `/etc/weft/token`, root alone) and the key that seals secrets, and runs it under systemd on port 4700,
or the next free one. It then connects the server to itself and installs its agent and router as on any other
server, waits for it to come online, and says where the dashboard is and how to set up GitHub sign-in. Apps are named
under `<address>.sslip.io`, which reaches the server with no DNS to set up, unless `WEFT_DOMAIN` names a domain of
your own. Settings go after `sudo`: `... | sudo WEFT_DOMAIN=example.com bash`. Running it again keeps the token, the
key, the data, the ports and any line of your own in `/etc/weft/control-plane.env`. The control plane answers over
plain HTTP until it is put behind HTTPS and `WEFT_PUBLIC_URL` names that address (decision 0060).

Releases are made by the Release workflow, started by hand. Every file in one has a provenance attestation
(`gh attestation verify <file> --repo Weftsh/weft` names the commit and the workflow run that built it), and the
release's SBOM lists every dependency, Rust and JavaScript. Its `SHA256SUMS` is signed with Weft's release key, which
every agent checks before it takes the release (decision 0069): the workflow needs the `WEFT_RELEASE_SIGNING_KEY`
secret (an Ed25519 private key, PEM, `openssl genpkey -algorithm ed25519`) and the `WEFT_RELEASE_PUBLIC_KEY` variable
(its raw public key in hex, `openssl pkey -in key.pem -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n'`),
and refuses to start without them.

From the source, everything runs on one machine: the control plane, an agent that builds deploys, and the router that serves
them (plain HTTP for now: TLS and DNS come next). The control plane keeps its data in memory unless you set
`WEFT_DATABASE_URL` to a Postgres database, which it migrates at start, and `WEFT_SECRET_KEY`
(`openssl rand -hex 32`) to seal environment variables under.

```sh
export WEFT_TOKEN=$(openssl rand -hex 32) WEFT_AGENT_TOKEN=$(openssl rand -hex 32)
cargo run -p weft-control-plane &                                  # the API on 127.0.0.1:4700
WEFT_DATA_DIR=/tmp/weft cargo run -p weft-router &                 # serves builds on 127.0.0.1:8080
WEFT_CONTROL_PLANE=http://127.0.0.1:4700 WEFT_SERVER_ID=srv_laptop WEFT_DATA_DIR=/tmp/weft \
  cargo run -p weft-agent &                                        # claims builds, clones, runs them
cargo run -p weft-cli -- projects create hello --repo <owner>/<a public repo>
cargo run -p weft-cli -- deploy hello --dry-run                    # where it would build, its URL, what it replaces
cargo run -p weft-cli -- deploy hello
curl -H "Host: hello.weft.localhost" http://127.0.0.1:8080/        # the build, with its own redirects and headers
```

To connect a real server, `cargo run -p weft-cli -- servers connect <host> [--user deploy]` makes it an SSH key
of its own (the private half sealed, never shown) and prints the line that adds the public half to the server.
Then `weft servers install <id>` connects over SSH with that key, checks the server (Ubuntu 24.04+ or Debian 13+
on x86-64 or arm64, systemd 254+, root or passwordless sudo: decisions 0016 and 0091) and installs nothing on one that
fails, saying what to change. On one that passes it runs the install script as root: the agent and router as
systemd services, from a release it checks against the release's `SHA256SUMS`, and the agent dials out. The router
takes ports 80 and 443, or, when another program holds one, the next free port from 8080 or 8443, saying which
program and what to forward to it; a reinstall keeps the ports chosen and restarts both, so a new release takes
over at once (decision 0060). The server's own SSH key is kept the first
time, and a server that presents another later is sent nothing. `weft servers install-script <id> | ssh
root@<host> bash` does the same by hand. `weft servers remove <id>` takes a server back out of the team: refused while
an app runs on it, it takes Weft off the server over SSH with the `weft-uninstall` every install leaves there, forgets
the server's SSH key and refuses its agent's key from then on; a server it cannot reach is removed all the same, and
the answer says to run `sudo weft-uninstall` there (decision 0063). `weft servers rotate-key <id>` replaces the key
Weft holds for a server: the new one goes on and is checked before the old one comes off, so Weft is never locked out,
and the server's other keys are left as they were. `weft servers revoke-key <id>` forgets it and takes it off the
server; the agent carries on over its own connection, and rotating afterwards makes a key to add by hand. A server that
lets its user in by password is installed with `weft servers install <id> --password`, the password read from
`WEFT_SSH_PASSWORD` or one piped line: Weft signs in with it once to add its key and keeps it nowhere (decision 0070).
Each server's agent gets a key of its own, naming its team and itself,
signed by the control plane: it acts as that server and no other, and sees only its own team's work (decision
0041). Each build and app gets one too, `WEFT_TOKEN`, naming its team, project and environment, beside
`WEFT_API_URL` and `WEFT_PROJECT`: it is how an app queues its own background jobs (`weft jobs enqueue --path
/api/email --payload '{...}'` run in production, or a POST to the API) and keeps its files (`weft blobs`), and the API
refuses it everything else (decisions 0057 and 0058). Both kinds are signed under keys derived from `WEFT_SECRET_KEY`, so they last
as long as it does. `WEFT_AGENT_TOKEN` is the operator's own, for an agent started by hand as above, and is never written
onto a server. It downloads a release, which the hand-started
Release workflow publishes; set `WEFT_RELEASES_URL` and `WEFT_RELEASE_VERSION` to use your own builds, with a
`SHA256SUMS` beside them (`sha256sum -- * > SHA256SUMS`). The release is unpacked in
`/var/lib/weft/releases/<version>/`, and both services start `current` there. When the control plane names another
release, its servers' agents move to it in stages, as they claim work: the canary (1% of servers, at least one), then
10%, then all, each stage once every server it reached runs the release. An agent takes a release only once Weft's
signature on its `SHA256SUMS` (`SHA256SUMS.sig`) checks against the key it was built with, keeps the release before
it, and goes back to it by itself when the new one will not start three times or cannot reach the control plane. A
server that goes back halts the rollout, and `weft agents halt` does the same: every server that took it goes back.
`weft agents rollout` says where it stands, and which servers cannot update themselves and must be installed again
(both are the operator's, with `WEFT_TOKEN`; decision 0069). Your own builds update themselves only when built with
`WEFT_RELEASE_PUBLIC_KEY` (the raw Ed25519 public key, hex) and their `SHA256SUMS` signed with its private half
(`openssl pkeyutl -sign -rawin -inkey key.pem -in SHA256SUMS -out SHA256SUMS.sig`).

With several servers, each app (a project's production, or its previews) is placed on the one with the most
free memory when it is first built, and is built and served only there from then on (decision 0024).
`weft servers list` shows each server's memory, what its apps set aside, which apps it holds, how many of them run,
are idle, frozen or waking, and how many more productions or projects' previews fit (decision 0097), as each
server's row in the dashboard does. Agents
report their server's memory and processors; `WEFT_MEMORY_MB` and `WEFT_CPUS` on an agent offer apps less than the
whole server (the autoscaler weighs apps' CPU against the processors, decision 0093). A server
whose agent has not called for a minute shows as offline, and its team is told once in the activity log (`weft
activity`), and once more when it is back: its apps keep serving as they were, and deploys to it wait until it is
back (decision 0074). A server
takes production apps, previews and builds until you say otherwise: `weft servers label srv_2 preview` keeps
production off it. Label one or more servers `build`, the others `prod` or `preview`, and connect a bucket, and every
deploy is built on a build server and kept in the bucket, and the server that runs it takes it from there and is ready
once it has it, so the servers that run apps stay calm while builds run. A build that fails there fails the deploy,
naming the build server, and the app's server builds nothing; with no build server online, or no bucket, the app's
server builds it itself (decision 0094). It also shows where each server is reached: its agent reports the address its route to the
control plane leaves from, which on most servers is their public one, or `WEFT_PUBLIC_ADDRESS` on a server
behind NAT. That is where Weft points the names of the apps it serves (decision 0050). Set
`WEFT_DNS_LISTEN=0.0.0.0:53` on the control plane and it answers DNS for the platform and previews domains
itself: each app's production name and each branch's preview name resolve to the server that runs it as soon
as a deploy goes live, and stop resolving once nothing runs there. Point the domains' NS records at your
control planes, named by `WEFT_DNS_NAMESERVERS` (comma-separated; the host of `WEFT_PUBLIC_URL` by default,
and never a name inside the domains themselves). Only public addresses are published, unless
`WEFT_DNS_PRIVATE_ADDRESSES=1` on a network of your own. It answers for nothing else and looks nothing up for
anyone. `node tools/e2e/resolve.mjs shop.weft.localhost` asks it as a resolver would. If your domains are
Cloudflare zones, set `WEFT_CLOUDFLARE_TOKEN` instead (an API token with Zone → DNS → Edit on them, and nothing
more): the same names go into those zones as DNS-only records whose comment says Weft keeps them, and Weft
never touches a record without that comment. If they are Route 53 hosted zones, set
`WEFT_ROUTE53_ACCESS_KEY_ID` and `WEFT_ROUTE53_SECRET_ACCESS_KEY` (and `WEFT_ROUTE53_SESSION_TOKEN` for a
temporary key) for a key allowed `route53:ListHostedZonesByName`, `route53:ListResourceRecordSets` and
`route53:ChangeResourceRecordSets` and nothing more: each name Weft keeps there has a TXT record beside it that
says so, Weft never changes a name without one, and a name where you have records of your own is left to you
(the control plane's log says which). Names are published in one of these places, never two.
Where the control plane publishes names (any of these three) and sign-up is closed, the routing table offers the
operator's servers the previews wildcard, `*.<previews domain>`, to prove by DNS-01: a server's agent hands each
challenge's value to the control plane (`PUT /v1/agent/challenges`), which publishes it where the names go,
answers once it is published, and takes it down when asked (`DELETE`). Only `_acme-challenge.<previews domain>` is
taken, and only from a server of the operator's own team; set `WEFT_PREVIEW_WILDCARD=0` to offer it to nobody
(decision 0101).

To let Weft create servers in your own cloud account instead (decision 0021):
`HCLOUD_TOKEN=... weft clouds connect hetzner --region fsn1 --max-servers 3` (or `digitalocean` with
`DIGITALOCEAN_TOKEN`, `vultr` with `VULTR_API_KEY`; the token can also be piped in), then
`weft servers create hetzner`. The server installs Weft on its first boot with cloud-init, no SSH, and shows as
`provisioning` until its agent calls; `weft servers destroy <id>` removes it. Weft never runs more than the
account's limit, and lists and removes only servers it made. To reach a provider's API through a proxy, set
`WEFT_DIGITALOCEAN_API_URL`, `WEFT_HETZNER_API_URL` or `WEFT_VULTR_API_URL` on the control plane; the e2e stack
points all three at a stand-in (`tools/e2e/cloud.mjs`).

Scaling works at two levels. First, an app gets more replicas on its own server as traffic grows (decision
0035). The router sends each request to the replica with the fewest in flight, and the agent runs enough
replicas that none has more than eight at the busiest moment of the last ten seconds. It adds them at once, up
to eight or what the server's memory fits, and removes them one a minute once traffic is calm. A deploy starts
as many replicas as production runs, and the old ones leave only once the router has let go of them, so no
request is dropped. Workers run once, and crons fire once, however many replicas there are.

A server that comes back with a new data folder (a disk replaced, the server reinstalled) builds its apps
again by itself (decision 0036). It tells the control plane which routed revisions it has no build for, and
each is built there from the commit it was deployed at, so it serves the same code; the deployments are left as
they were.

Second, a connected account is autoscaled (decision 0025): every half minute the control plane looks at the pool, and
when apps set aside more than 80% of the memory on active servers, or a build waits for an app no server has
room for, it adds a server there, within the limit. It weighs load as well (decision 0093): a server running two or
more apps is busy when they use more than 80% of its processors for three minutes running, when one of them answers
at least twice as slowly while asked half as often again, or when their requests are rising fast enough to fill it within ten
minutes, about the time a new server takes to take its first app. Then the busiest app (the slow one, when that is
the reason) moves to a quiet server with room, as a drain's apps do, or a server is added for it and the app moves
there once it has called in. Some server always keeps room for one more production app (512 MB), so a deploy lands on
headroom rather than on a booting server. Agents say how many processors they have (`WEFT_CPUS` on the agent says
otherwise). `weft activity` says what it did and why, with the
figures, beside every change people made, under who made it (decision 0029). `weft clouds scaling hetzner dry-run` makes it only say what it would do (`off` leaves the account to
you). When the load is low, a server Weft made is drained and then destroyed: its apps move to your other servers
first, one at a time (decision 0071), unless one fits nowhere or is a production that a custom domain reaches by
that server's address, which only you can point elsewhere; then it is kept, and `weft activity` says why. `weft
servers drain <server>` moves a server's apps off by hand (`weft servers undrain` stops it, letting the move under
way finish), and `weft servers destroy` refuses a server that still runs any. Servers you connected yourself are never removed. A server whose agent has not called in 15 minutes after it was made
is given up on and destroyed, and a server whose creation went unanswered keeps its place under the limit until
the provider is asked what it holds, so nothing is billed unseen or made twice (decision 0038).

With servers in a connected account, edge mode gives every app one address that survives a server (decision
0086): `weft edge enable --cloud hetzner` takes a floating address from the provider (a Floating IP on Hetzner, a
Reserved IP on DigitalOcean or Vultr) and puts it on the two servers there with the most room. The holder
answers at it, the standby takes it when the holder goes offline or its router stops, and Weft's names point at
it. A connection for an app on another of your servers is passed on whole by the holder, its TLS untouched, with
a PROXY header naming the visitor, so that app's firewall and access log see who it was. `weft edge` says who
holds it; `weft edge disable` points every name back at its own server and gives the address back two minutes
later, and the account cannot be disconnected until it has. The Servers page in the dashboard does the same.

To deploy on every push, set `WEFT_GITHUB_WEBHOOK_SECRET` on the control plane and add a webhook to the
repository on GitHub: payload URL `https://<control plane>/v1/webhooks/github`, content type
`application/json`, the same secret, the push and pull request events. Each pushed branch deploys at its
commit: the project's production branch goes live when it is ready, other branches get their preview (decision
0007). The repository's own `vercel.json` (or `platform.json`) may skip a push, as on Vercel: a branch whose
`git.deploymentEnabled` is off, or one its `ignoreCommand` exits 0 for, run in the project's folder with Vercel's
`VERCEL_GIT_COMMIT_REF`, `VERCEL_GIT_COMMIT_SHA` and the rest, on a checkout holding the branch's last 10 commits.
A skipped deploy says what skipped it and never goes live; a deploy someone asks for builds whatever the rules
say (decision 0068). Every open pull request gets one comment with its preview's link and how its build stands,
edited as builds finish (decision 0032): written by the team's installation of Weft's GitHub App (below) with a token
for that one repository (decision 0092), or, for a repository no installation of the team covers, with
`WEFT_GITHUB_TOKEN` when the control plane has it (a fine-grained token with "Pull requests: write" on the
repositories). Once a preview is routed, the server that built it requests its front page
through its router and takes a screenshot of it in headless Chrome, and the comment shows both; the deployment
keeps how it answered (decision 0084). `WEFT_SCREENSHOT_IMAGE` on the agent names another Chrome image, or none
when empty.

Private repositories are read through Weft's GitHub App (decision 0045). Register a GitHub App with "Contents:
read", "Metadata: read" and "Pull requests: Read and write" (decision 0092), the push, pull request and installation events sent to the same webhook URL with the
same secret, and its Setup URL at `<WEFT_PUBLIC_URL>/v1/github/installed` ("Redirect on update" on). Give the
control plane `WEFT_GITHUB_APP_ID`, `WEFT_GITHUB_APP_SLUG` (the name in its address) and `WEFT_GITHUB_APP_KEY` (the
path of its private key's PEM file), with GitHub sign-in set up as below. Someone who installs it on their own
account, or on an organisation they are an admin of, comes back through sign-in, and the installation becomes
their team's alone: `weft github repos` lists what it covers. Each build then clones with a token GitHub gives for
that one repository, read-only, for an hour, a push the App delivers deploys only that team's projects, and each
pull request's comment is written with a token that writes that repository's pull requests alone.

A team can connect its own S3-compatible bucket (AWS S3, DigitalOcean Spaces, Cloudflare R2, Backblaze B2, MinIO;
decision 0046). The control plane writes, reads and deletes a test object first and keeps nothing if one fails,
naming the permission to add; the secret is sealed and never shown again:

```sh
cargo run -p weft-cli -- storage policy --bucket acme-weft                  # the key's least-privilege policy, to paste
AWS_SECRET_ACCESS_KEY=... cargo run -p weft-cli -- storage connect --endpoint https://s3.eu-central-1.amazonaws.com \
  --region eu-central-1 --bucket acme-weft --access-key-id AKIA...          # objects under weft/ unless --prefix
cargo run -p weft-cli -- storage show                                       # the place and the key's id, never the secret
```

Each server then keeps every build it makes in the bucket, and a server that lacks one (a new disk, an app moved
to it) takes it from there instead of building again; variables stay with the control plane. A control plane checks
only buckets at public addresses unless `WEFT_STORAGE_PRIVATE_ENDPOINTS=1` (a self-hosted one whose MinIO is on its
own network).

Configuration and secrets are environment variables, set for production, previews or both, kept encrypted,
and given to builds and apps from the next deploy (decision 0006):

```sh
cargo run -p weft-cli -- env set hello DATABASE_URL postgres://...     # or pipe the value in, out of shell history
cargo run -p weft-cli -- env set hello DATABASE_URL x --dry-run        # what it would replace; nothing changes
cargo run -p weft-cli -- env list hello                                # names and environments, never values
cargo run -p weft-cli -- env pull hello --environment preview > .env
```

On your own machine, `weft link shop` ties a folder to a project (or `weft link` finds it from the git remote), so
`weft deploy`, `weft logs` and `weft env list` there need no name, and `weft dev` runs the app with the project's
preview variables at `http://<branch>--shop.localhost`, the command a deploy would find (`devCommand` or the
framework's `dev` script) (decision 0033).

`weft deploy shop --folder .` deploys a folder as it is on this machine, committed or not, a git checkout or not
(decision 0096): what `git add -A` would commit, or outside git everything but `.git`, `node_modules`, `.weft` and
`.env` files, at most 100 MB packed. It goes straight to the team's bucket by a URL the control plane signs, or,
for a team with no bucket, to the control plane, which holds it only until its build has ended; the server that
builds it checks it against what was packed before unpacking it. Add `--branch feature/login` for a preview, or
`--dry-run` to see what it would deploy and send nothing. A folder deploy has no commit, so it is never built again
from source on another server: with a bucket its build is kept there, as every build is.

Production also answers on custom domains: `cargo run -p weft-cli -- domains add hello www.example.com` says the
record to make at the domain's DNS provider (decision 0064), and `weft domains list hello` says where each domain
stands as a visitor finds it (decision 0098): waiting for its record, pointing somewhere else (Vercel, say), pointing
here with its certificate not served yet, or live. The control plane asks DNS as a visitor's machine does (the first
nameserver in `/etc/resolv.conf`, or `WEFT_DOMAIN_RESOLVER`, such as `1.1.1.1:53`), then asks HTTPS of production's
own address with the domain's name (port 443, or `WEFT_DOMAIN_HTTPS_PORT`), never of an address the domain's owner
chose. A domain belongs to one project, and the platform's own domains are never a project's to claim.

An installed server's router serves HTTPS on port 443 (`WEFT_ROUTER_TLS_LISTEN`) with certificates it gets
itself from Let's Encrypt, answering the HTTP-01 challenge on port 80, for every host whose build it has; it
renews them 30 days before they run out, and sends plain HTTP to HTTPS once a host has one (decision 0018).
`WEFT_ACME_DIRECTORY` points it at another ACME authority. Names reserved for tests and local networks
(`.localhost`, `.test` and the like) stay on plain HTTP, unless `WEFT_ACME_ROOT` names a test authority's root,
which issues for them. Where the routing table offers the previews wildcard (above), the router first asks for
`*.<previews domain>`, handing its DNS-01 value to its agent, which has the control plane publish it; every preview
is then served with that one certificate from its first request. Until it has one, or once the authority refuses it
(Let's Encrypt issues five a week for the same names), each preview gets its own by HTTP-01 and the wildcard is
asked for again an hour later (decision 0101).

Previews are closed to anyone the router cannot identify. With GitHub sign-in on, a browser opening a preview
is sent to sign in, and the router lets in the team's members (decision 0014): it checks each request itself,
from a grant the control plane signed for that preview and that browser, and the members in its latest routing
table, so removing a member closes their previews within seconds. CI and coding agents open previews with a
bypass token (decision 0009): `cargo run -p weft-cli -- bypass create hello` prints one, once; send it in the
`x-weft-protection-bypass` header. Set `WEFT_ROUTER_SCHEME=https` on a router behind TLS.

Each project says who else may open its previews (decision 0019): `weft access allow shop org:acme` (or
`team:acme/design`, `user:octocat`), `weft access deny shop team-members`, and `weft access protect-production
shop on` to ask for sign-in on production and its custom domains too. `weft access show shop` shows the policy;
routers check it on every request. For a reviewer without GitHub, `weft access allow shop share-links` and then
`weft share shop --branch feature/login --days 3` prints a link to that preview that stops working when it runs
out; denying `share-links` stops every link at once (decision 0020).

The app is told who opened it (decision 0059). A request the router let in by GitHub sign-in reaches the app with
`x-weft-identity`, a JWT naming the person (`login`, `sub` `github:<login>`) for that host for a minute, signed with
EdDSA by a key of the server's own; every app process is given its public half as a JWK in `WEFT_IDENTITY_KEY`, so
with `jose`: `jwtVerify(header, await importJWK(JSON.parse(process.env.WEFT_IDENTITY_KEY)), { issuer: "weft",
audience: host })`. A share link, a bypass token or a production that asks nobody names nobody, and the header a
visitor sends is dropped on every request, so the one an app reads is its server's or none. Who was let in and who
was not is in the project's logs from the process `access`, a line a minute for each person or credential and address
(`allowed octocat (GitHub) from 203.0.113.9 at feature-login--shop.preview.weft.sh: 14 requests`), and never a path:
`weft logs shop`, its MCP tool and the dashboard show them with the app's own lines.

The control plane keeps a project's newest 5,000 lines and each build's 2,000; its servers keep all of them, 14 days
and 256 MB a project on each (decision 0085). `weft logs shop --whole` reads every line from each server that routes
one of the project's apps, through a link the control plane signs for five minutes, and prints them merged by time,
so `| grep` works as on one machine; `--json` prints the links, MCP's `get_whole_log` gives them to agents, and the
dashboard's Logs tab opens them in a tab of their own. Each server's router answers its own part, at
`/.weft/logs?grant=…` on a host it routes, to that link alone. Where a server's names do not resolve to it yet,
`WEFT_LINKS_VIA=http://203.0.113.9:8080` has the CLI read each link through that address, with the link's host as
its `Host`.

A command runs once against an app as it is deployed (decision 0083): `weft run shop "npx prisma migrate deploy"`
runs it on the server that runs production (or the deployment `--deployment` names), in a container that sees a
throwaway copy of its build and nothing else of the server (for an app built from its Dockerfile, a copy of its image,
run by the image's own shell in its working directory), with the variables the app was built with, prints what it
prints, and exits with its exit code. What it changes on disk goes with the copy; what it changes in a database
stays. It is tried once: a server that goes quiet while it runs fails it rather than run it twice. `--detach` starts
it and `weft runs get shop <id>` reads it; its lines are in `weft logs shop` as `run:<id>`, redacted; MCP's
`run_command` and `get_run` do the same for agents.

Each project has a firewall at the router (decision 0056): `weft firewall block shop 203.0.113.0/24` refuses a
range, `weft firewall allow shop 198.51.100.0/24` lets in that range alone (a block inside it still wins), `weft
firewall limit shop 100 --per 60` holds each address to 100 requests a minute (`off` to stop), `weft firewall
remove shop <range>` takes a rule away and `weft firewall show shop` shows them. Refused addresses get 403, those
over the limit 429 with `Retry-After`, before sign-in, routes or a wake. The visitor is the connection's address;
a router behind a proxy names it with `WEFT_TRUSTED_PROXIES=10.0.0.0/8` (ranges, comma-separated) to read the
proxy's `X-Forwarded-For`. The server's own crons pass with a key the agent keeps beside the builds.

What every process prints is in one stream, with variables' values redacted (decision 0008), builds included as
they run: `cargo run -p weft-cli -- logs hello --follow`, or the `get_logs` MCP tool. Each build's output is also
kept with its deployment, the newest 2,000 lines of each of a project's 50 newest builds (decision 0053):
`cargo run -p weft-cli -- deployments logs hello <id>`, `get_build_log`, or "Build output" on the deployment's row in
the dashboard, which follows a build while it runs.

What each app did is counted by the minute where it runs (decision 0054): the router counts every request by how
it was answered, how long the answer took and the bytes it sent, the agent adds the CPU and memory the app's
processes used and sends each minute as it goes, and the control plane keeps a day of them:
`cargo run -p weft-cli -- metrics hello` (the last hour; `--minutes`, `--deployment <id>`, `--json`), the
`get_metrics` MCP tool, or the project's Metrics tab in the dashboard, which charts the last hour, six hours or day.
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
team's activity log (`weft activity`). `cargo run -p weft-cli -- uptime hello` (or the `get_uptime` MCP tool) says
whether production is up and since when, the share of the last day's checks it answered, its outages of the last
30 days and the last hour's checks. A frozen production is answered for by its router and not woken. A control
plane that shares a machine or a private network with its servers sends every check to one address instead:
`WEFT_UPTIME_VIA=http://127.0.0.1:8080`.

A repository needs no deploy config. Weft reads `package.json` and the lockfile, picks the package manager
(npm, pnpm, Yarn or Bun) and the framework (Next.js, Astro, SvelteKit, React Router, Nuxt, Remix, Vite, Gatsby,
Create React App, or a Node server with a `start` script), then installs, builds and serves it with that
framework's preset, as Vercel does. A `vercel.json` or Procfile that leaves build settings out gets them from
the same preset; what it sets always wins (decision 0011). Next.js runs as its own server (`next start`), so ISR,
`/_next/image` and route handlers work as Next.js defines them, their caches beside the revision (decision 0075). A project in a monorepo names its directory, as
Vercel's Root Directory does: `weft projects create site --repo acme/monorepo --root-directory web/site`
(`weft projects update` changes it for the next deploy). Its config is read, its commands run and what it
serves is found there. Each project's production branch is the one it names, as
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
(decision 0098).

The server needs no Node of its own: the agent fetches the one each repository asks for (decision 0090). It reads
`engines.node`, else `.nvmrc`, else `.node-version` (`20.x`, `^20.11`, `lts/*`), and chooses the newest LTS release
that satisfies it, or the newest LTS release when nothing asks. The package manager is the one `packageManager`
names (`pnpm@9.15.0`), else the lockfile's at its latest. Node comes from nodejs.org, checked against the release's
`SHASUMS256.txt`, and package managers from the npm registry, checked against its integrity and any hash
`packageManager` pins. Each is kept under `<data>/toolchains` until nothing has used it for 30 days. The build's log
says "Node 20.20.2, fetched from nodejs.org", or "kept on this server". The build, the app, `weft run` and a rebuild
on another server all run on those exact versions, and `weft deployments list` and the dashboard say them: "runs on
Node 20.20.2 with pnpm 9.15.0". A range no release satisfies, or a download that does not match its sum, fails the
build, saying so. `WEFT_NODE_DIST` and `WEFT_NPM_REGISTRY` name a mirror. `WEFT_NODE_DIST` set empty turns this off,
for a server that cannot reach either: builds then use the server's own runtimes. An app built from its Dockerfile runs
on what its image has.

Each build starts from what the project's last one kept, as on Vercel (decision 0079): its package managers'
downloads, in the home every command is given, and its framework's cache (`.next/cache` for Next.js), production's and
previews' kept apart (a preview with nothing of its own starts from production's). Servers keep it under
`<data>/cache/<project>`, and in the team's bucket too when one is connected, so a server new to the project starts
warm. The build's log says which it started from; `VERCEL_FORCE_NO_BUILD_CACHE=1` among the project's variables starts
from nothing, and a cache grown past 1 GB is dropped.

A repository can instead say all of it in one file of Weft's own, `platform.json` (decision 0061): vercel.json's
keys that Weft applies, said the same way, and a Procfile's processes as `processes` (`web` takes HTTP traffic,
`release` runs before a revision takes traffic, any other name is a worker). It comes first: a `vercel.json` or
Procfile beside it is named on the deploy as not used. Every key is checked against its schema
(`skills/weft/platform.schema.json`, served at `https://weft.sh/schema/platform.json` for `$schema`), so a key
Weft does not know stops the deploy and names where it is, where in `vercel.json` it would be a warning. It is
committed in plain text: a variable whose name says it is a secret gets a warning to set it with `weft env set`.

A build that leaves `.vercel/output` (Vercel's Build Output API v3, which SvelteKit's `adapter-vercel`, Astro's
`@astrojs/vercel` and Nuxt's Vercel preset write) is served from it, as Vercel would (decision 0023): its
`config.json` routes decide between its static files, a redirect, and its Node functions, which run in one
host process per deployment that the agent writes beside the build and freezes and wakes like any app. Edge
functions run in that host too, under Node, until workerd does (decision 0027), and the deploy says so.
Middleware, as Next.js writes it, runs before the routes go on: it can redirect, refuse, rewrite, or let the
request on with headers and cookies of its own (decision 0048). Each function is held to its `maxDuration`, from
vercel.json's `functions` (`api/*.js`, `app/api/**/*`) or its own `.vc-config.json`: a request it runs past is
answered 504 (decision 0067). Prerender caching and route conditions are named on the deploy as not run yet.

A `vercel.json` with `images` gets Vercel's image optimisation from the router (decision 0022):
`/_vercel/image?url=/photo.png&w=640&q=75` answers the deployment's own image resized to one of its `sizes`, in
WebP for browsers that take it, kept so each is made once. Images from the hosts its `remotePatterns` or
`domains` allow are fetched once per deploy and optimised the same way, never from a private or local address
whatever the patterns say (decision 0026).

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
says), then the job is dead. Each delivery is in the logs, from `job`, and `weft jobs list`, or the project's Jobs
tab in the dashboard once it has queued one, shows where each job stands (decision 0057).

Blobs are a project's files in the team's own bucket, under `blobs/<project id>/`: uploads, exports, avatars.
`weft blobs put shop --file avatar.png --path avatars/ada.png` and `weft blobs get shop --path avatars/ada.png --out
copy.png` move the bytes straight between this machine and the bucket, by a URL the control plane signs for that one
file (a PUT for 15 minutes, a GET for an hour unless `--expires` says between a second and 7 days), so no file passes
through Weft. `weft blobs url` prints such a URL for a browser or a colleague, and `weft blobs list` and `rm` list and
remove. Paths are letters, digits, `.`, `_`, `-` and `=`, in parts separated by `/`. The app does the same with its
`WEFT_TOKEN`, production's alone: a preview runs any branch's code, so its key cannot reach production's files. A team
with no bucket is told to connect one (decision 0058).

A repository whose Procfile has a `web:` line is an app: the agent starts it with a `PORT` once it is built,
the deploy goes live only when it listens there, and the router passes it every request its files do not
answer. A `release:` line (migrations, say) runs after the build; if it fails, the deploy does not go live. A
process that crashes is started again at once, then after 10s, 20s, 40s and up to five minutes while it keeps
crashing; a minute up and it is forgiven. Each process runs in a container of its own (runc, decision 0047): it sees the system's
programs, its language runtime and its own build, read-only but for the build, and nothing else of the server (not
the agent's token, not another app), as `nobody` or the build's owner, held to its memory (512 MB in production,
256 MB for a preview), a core (half for a preview) and 1024 processes (256): in a cgroup of its own, under `/weft`
when the agent is root, and beside the agent in the cgroup systemd hands its unit when it is not (decision 0078;
systemd 254 or later: Ubuntu 24.04, Debian 13). A preview
promoted to production is raised to production's limits without a restart. `WEFT_RUNTIME=processes` runs plain
processes of the agent's user instead, as an agent with no runc does, and says so as it starts. An app's `PORT` is
in 20000-29999, which the install closes to everyone but the server itself (nftables, decision 0076): an app that
listens on every address is still reached only through the router, with its sign-in, firewall and rate limits.

A repository with a Dockerfile, and no `platform.json`, `vercel.json` or Procfile, is built into an image on its
server and runs as that image says (decision 0077). The agent builds it with buildah, as the `weft` user with no
daemon, with the project's build variables as build arguments (only the `ARG`s it declares see them), keeping the
layers for the next build; the build log shows each step. The image runs in runc on its own filesystem, with its own
entrypoint, command, variables and working directory, in a network of its own that pasta joins to the server's: the
router reaches it on its Weft port, forwarded to the lowest port the image exposes (else 8080), which `PORT` says
too, so an app that listens on a port of its own works. It sees none of the server's folders and none of the agent's
settings, cannot reach the server's own loopback, and runs as the container's root, which is `weft`, or `nobody`
where the agent is root, never root on the server. The install puts in buildah, passt and uidmap, and gives `weft`
subordinate ids so a Dockerfile's `RUN chown` works.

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

A frozen app keeps what it had in memory where the agent can snapshot its container (decision 0052): the agent is
root with the capabilities CRIU needs, and CRIU is installed (`apt install criu` from Ubuntu 26.04; CRIU's PPA on
24.04). Freezing then checkpoints each process a wake would start into `<data>/snapshots/`, readable by root
alone, and the request that wakes it is answered by the same process, restored where it was (0.14 s for a Node
app in `docs/e2e.md`, flow 31). Anywhere else, and whenever a snapshot cannot be taken or restored, frozen means stopped and a wake
starts the app afresh, with a line in its project's logs saying why. The agent says which as it starts.

People sign in with GitHub (decision 0013). Create a GitHub OAuth app whose callback is
`<WEFT_PUBLIC_URL>/v1/auth/github/callback`, give the control plane `WEFT_GITHUB_CLIENT_ID`,
`WEFT_GITHUB_CLIENT_SECRET` and `WEFT_PUBLIC_URL`, and add the team's members by GitHub login with the
operator's token: `cargo run -p weft-cli -- members add <login>`. On GitHub Enterprise Server, set
`WEFT_GITHUB_URL` and `WEFT_GITHUB_API_URL` (`https://github.example.com` and `.../api/v3`) as well. A member
then runs `weft login`, signs in in the browser, and the CLI keeps a token of their own (in
`~/.config/weft/credentials.json`), which works for 90 days, then `weft login` makes a new one (decision 0066).
Anyone can sign in with GitHub, but only members get a token, and removing a member stops their token on its next
use. A control plane open to everyone, as the hosted one is, sets
`WEFT_OPEN_SIGN_UP=1`: then someone who signs in and is on no team gets a team of their own, named for their login,
as its first member, and connects their own servers to it (decision 0041). Without it, only people a member adds may
act.

A browser signed in with GitHub uses the API with its session, as the dashboard does (decision 0042): a member's
session acts for their team, a change it asks for must come from the control plane's own pages (another site's
is refused with 403), and `POST /v1/auth/sign-out` ends it everywhere. Point `WEFT_DASHBOARD_DIR` at the
dashboard's built files (`pnpm --dir web/dashboard build` makes `web/dashboard/out`) and the control plane serves
them at every path the API does not answer: a member signs in with GitHub and sees and makes their team's
projects, through the same operations as the CLI and MCP. Someone signed in but on no team is told who can add
them.

A coding agent gets a token of its own, which reaches one project, its previews only unless you say production
too, for 30 days unless you say otherwise (decision 0030): `weft tokens create --name claude --project shop`
prints it once (`--reach production`, `--days 7`). With it the agent can deploy branches, read logs, set preview
variables and make preview bypass tokens; deploying the production branch, rolling back or touching another
project is refused with exit code 4. `weft tokens list` shows what each token reaches and until when, `weft
tokens revoke <id>` stops one at once, and `weft activity` names the agent token behind every change.

Any write can be sent again safely with an idempotency key (decision 0031): `weft deploy shop --idempotency-key
deploy-42` run twice deploys once and answers the same both times; MCP tools take `idempotency_key`, and the API
reads the `Idempotency-Key` header. A different request under a used key is refused, and keys last a day.

Moving from Vercel: `VERCEL_TOKEN=... cargo run -p weft-cli -- import vercel <project>` makes a Weft project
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

A hosted control plane given `WEFT_POSTHOG_KEY` sends product analytics to PostHog (decision 0028): every
operation by its contract id, and the funnel's sign-in (with the site's UTM and referrer), first server and
live URL, by team and never by person. Without the key nothing is sent anywhere.

A hosted control plane given Stripe's keys bills each team for its plan (decision 0087): `WEFT_STRIPE_SECRET_KEY`,
`WEFT_STRIPE_WEBHOOK_SECRET` (Stripe's webhook pointed at `/v1/webhooks/stripe`) and `WEFT_STRIPE_PRICE`, a monthly
price by connected servers ($5.00 for the first two, $3.00 for each after, as graduated tiers the control plane checks
as it starts). A team is free until its first app is live; after that, new deploys and a third server wait for a
card. `weft billing` says where the plan stands, `weft billing checkout` prints a link to pay at and
`weft billing portal` one to Stripe's own portal; the dashboard has the same on the Team page's Plan tab. Without the
keys nobody is billed, and a self-hosted control plane never is. The e2e stack runs one against a stand-in for
Stripe with `WEFT_E2E_STRIPE=1 tools/e2e/up.sh` (`tools/e2e/stripe.mjs`).

A hosted control plane holds back what free subdomains attract with three settings, each off when unset (decision
0088). `WEFT_SIGN_UP_MIN_ACCOUNT_DAYS=30`, beside `WEFT_OPEN_SIGN_UP=1`, gives a team of their own only to someone
whose GitHub account is at least that many days old; anyone younger is told how long to wait, and a team may still add
them as a member at once. `WEFT_PROJECTS_PER_DAY` and `WEFT_SERVERS_PER_DAY` are how many projects and servers each team
may add in any 24 hours: what was added counts for those 24 hours whether or not it is still there, and the next is
refused with exit code 9, saying when it can be added. Servers the autoscaler adds are not counted.

On a control plane open to sign-up, anyone can report an app by its address, with no account, at `/report` (a form,
or JSON from a program); reports of one app for one reason count as one, and an address the control plane does not
serve is refused (decision 0089). The operator reads them with `weft abuse`, takes a project down with
`weft abuse takedown <project> --reason "..."` (its names leave DNS and its servers stop serving it within a minute,
deploys are refused, and its team sees why) and puts it back with `weft abuse restore <project>`. A project name that
reads like a brand's sign-in page (`paypal-login`) is refused. Given `WEFT_WEB_RISK_KEY`, a Google Cloud key for the
Web Risk API, each production's address is asked about every half hour in its first week and daily after, and one
Google lists as phishing, malware or unwanted software is taken down at once; one the operator restored is left
alone. Web Risk bills each lookup past its free tier to the key's project. The e2e stack runs it against a stand-in
with `WEFT_E2E_WEB_RISK=1 tools/e2e/up.sh` (`tools/e2e/webrisk.mjs`).

A control plane given an SMTP relay mails each team's alerts (decision 0100): a server gone offline and back, the
servers limit near, production down and back up, and a takedown and its restore, each to the addresses the team named
with `weft alerts add ops@example.com` (or on the Team page's Alerts tab) once someone has opened the link mailed there
and pressed Confirm. `WEFT_SMTP_URL` is the relay, `smtps://user:password@host:465` (TLS from the start) or
`smtp://user:password@host:587` (upgraded with STARTTLS, and refused without it), `WEFT_ALERTS_FROM` the address mails
come from, and `WEFT_SMTP_CA` a file of PEM certificates to trust beside Mozilla's roots, for a relay of one's own. A
team is sent 30 alert mails an hour at most. Without the relay, alerts are in the activity log alone (`weft activity`),
as before. The e2e stack mails through a stand-in (`tools/e2e/smtp.mjs`) that writes each mail to `/tmp/weft-e2e/mail`.

Coding agents get the same operations as MCP tools: add `weft mcp` as a stdio MCP server (with
`WEFT_API_URL` and `WEFT_TOKEN` in its environment) to Claude Code or any MCP client. The agent skill in
`skills/weft/SKILL.md` (copy the folder into `.claude/skills/` in a project, or `~/.claude/skills/`) teaches
an agent the loop: deploy a branch, wait for it, read why it failed, fix, redeploy, and test the preview with
a bypass token. Its tests fail if it shows a command the CLI does not take or a tool `weft mcp` does not
serve.

Every command takes `--json`, and exit codes say what happened: 0 success, 2 usage, 3 invalid input,
4 unauthorized, 5 not found, 6 conflict, 7 control plane unreachable, 8 the team's plan is needed,
9 the team's allowance for the day is spent.

## Building

```sh
cargo xtask gates   # every gate CI runs
```

You need Rust (rustup installs the version pinned in `rust-toolchain.toml`), and for the full set of gates
`cargo-nextest`, `cargo-deny`, Java 11+ (for the TLA+ model checker) and Postgres (the gates start a throwaway
server for the Postgres adapter's tests). The marketing site, weft.sh, lives in `web/site` (Astro); its gate needs
Node 22, pnpm and Google Chrome (`web/site/README.md`). `CLAUDE.md` is the working guide for people and agents: architecture, the development
flow, testing standards and the gates.

## License

Weft is available under the [Functional Source License, Version 1.1, ALv2 Future License](LICENSE.md)
(FSL-1.1-ALv2). You can use, modify and self-host it for any purpose other than offering a competing commercial
service. Each release becomes available under the Apache License 2.0 two years after it is published.

Contributions are welcome; we will ask external contributors to sign a contributor license agreement on their
first pull request.
