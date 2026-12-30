# Self-hosting Weft

Run the whole platform, control plane included, on servers of your own. Using Weft once it runs is in the
[guide](guide.md), and the shortest way in is the [quick start](quick-start.md).

## One command

To self-host, run one command on a fresh Ubuntu or Debian server with systemd:

```sh
curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/self-host.sh | sudo bash
```

It checks the release it downloads against Weft's signature, with the key it carries, and installs nothing that is not
signed with it (decision 0189). It installs the control plane with Postgres (or uses the database `WEFT_DATABASE_URL`
names), makes the operator's token (kept in `/etc/weft/token`, root alone) and the key that seals secrets, and runs it
under systemd on port 4700, or the next free one. It then connects the server to itself and installs its agent and
router as on any other server, waits for it to come online, and says where the dashboard is and how to set up GitHub
sign-in. Apps are named
under `<address>.sslip.io`, which reaches the server with no DNS to set up, unless `WEFT_DOMAIN` names a domain of
your own. Settings go after `sudo`: `... | sudo WEFT_DOMAIN=example.com bash`. Make [the domain's DNS records](#dns)
first: from that run on, no app answers at its address under the domain before. Behind NAT, say where the internet
reaches the server with `WEFT_ADDRESS=<its public address>`, which its agent is told too, then and at every later
install (decision 0050). Running it again keeps the token, the
key, the data, the ports and any line of your own in `/etc/weft/control-plane.env`. The control plane answers over
plain HTTP until it is put behind HTTPS and `WEFT_PUBLIC_URL` names that address (decision 0060); from then on every
answer tells browsers to come back to it over HTTPS alone (decision 0183). Name the proxy in front of it too, by the
address it calls from (`WEFT_TRUSTED_PROXIES=127.0.0.1` for one on the same server, ranges split by commas): only a
proxy named there is believed about who a visitor is, and without it everyone who comes through it counts as one
visitor where visitors with no account are held to a rate.

## Upgrading, and going back

Run the same command again with `WEFT_VERSION` naming the release to move to, newer or older:

```sh
curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/self-host.sh | sudo WEFT_VERSION=<release> bash
```

It installs that release's control plane and starts it on the same database, which it migrates as it starts. Going
back works the same way: migrations only widen what the release before may do, so it reads and writes what a newer
one wrote (decisions 0112 and 0175). It then installs this server's agent and router from that release, as on any
server installed again: the agent restarts and its apps serve on, and the router hands its listening sockets to the
new release's, so no visitor is refused. The control plane names its own release, so every other server's agent moves
to it by itself, in stages, as below. This is not the kill switch: `weft agents halt` sends servers back to the
release they ran before, with the control plane left where it is.

## Changing the secret key

`WEFT_SECRET_KEY` seals every secret Weft keeps and signs every server's and app's key. To change it, run the script
with `rotate-secret-key`:

```sh
curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/self-host.sh | sudo bash -s rotate-secret-key
```

It makes a new key, writes it to `/etc/weft/control-plane.env` with the old one beside it in `WEFT_SECRET_KEY_BEFORE`,
and restarts the control plane. The control plane seals every value again under the new key, hands each server its
new key as it calls in, and gives each app its new key with its next deploy, while it still accepts the old one, so
apps keep serving and nothing that worked stops. Once `weft secret-key status` says nothing is left under the old
key, the script removes it and restarts the control plane again. It names what only people can do, and leaves the
change there: a deployment in service built before the change, to deploy again (until the change ends it keeps Weft's
API and its jobs, and after it, it loses them), or a server that is offline, to bring back. Run the command again once
they are done, and it ends the change. Preview sign-ins and share links made before the change stop working when it
ends: people sign in again, and links are made again.

The script is for a control plane alone on its database, as it installs one. With several on one database, change
them by hand in three restarts of each (decision 0176): first the new key in `WEFT_SECRET_KEY_NEXT` on every one; then,
on every one, the new key in `WEFT_SECRET_KEY` and the old in `WEFT_SECRET_KEY_BEFORE`; then, once `weft secret-key
status` says nothing is left, without `WEFT_SECRET_KEY_BEFORE`. A control plane that holds no key some value is sealed
under does not start, and says which setting would open it. If that key is truly lost, `WEFT_SECRET_KEY_LOST=1` starts
it anyway: those values stay unread, and `weft secret-key status` counts them, to be set again at their source.

## From the source

From the source, everything runs on one machine: the control plane, an agent that builds deploys, and the router that serves
them over plain HTTP on `127.0.0.1`. The control plane keeps its data in memory unless you set
`WEFT_DATABASE_URL` to a Postgres database, which it migrates at start, and `WEFT_SECRET_KEY`
(`openssl rand -hex 32`) to seal environment variables under.

The control plane opens 10 connections to its database at most, in all. Set `WEFT_DATABASE_MAX_CONNECTIONS` to change
that, for a database shared with others or reached through a connection pooler with a small pool of its own: to no
more than the database or the pooler allows it. About half of them may hold teams' locks, 3 of 5 at the fewest and never
more than 20, some while Stripe or a cloud is asked, so with many teams give it more: 30, say. Your servers' agents,
asking for work and reporting on their apps, have two in five at most, and two more while Weft's own background work
leaves them idle, so that a page never waits behind them: past a hundred servers, or with the database far away, more
connections have them answered sooner. It must be 5 or more, because listening for changes other control planes announce
holds one for as long as the control plane runs and up to three hold locks, and anything else stops it at start with
what it takes (decision 0244).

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

## Releases and agent updates

Releases are made by `main`'s Release workflow, started by hand, from a commit of `main` with its changelog's section on
top (decision 0215) that the heavy suites have passed: the vercel.json
corpus deployed as well as before, an upgrade from the two releases before it, and the PRD's load targets met
(decision 0174). Every file in one has a provenance attestation
(`gh attestation verify <file> --repo Weftsh/weft` names the workflow run that built it, whose name and the
release's tag say from which commit), and the
release's SBOM lists every dependency, Rust and JavaScript. Its `SHA256SUMS` is signed with Weft's release key, which
every agent checks before it takes the release (decision 0069): the workflow needs the `WEFT_RELEASE_SIGNING_KEY`
secret (an Ed25519 private key, PEM, `openssl genpkey -algorithm ed25519`) and the `WEFT_RELEASE_PUBLIC_KEY` variable
(its raw public key in hex, `openssl pkey -in key.pem -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n'`),
and refuses to start without them. Once a release is out, the same run installs it with the documented command on a clean
Linux machine and a clean Mac, and is red when that does not work (`tools/lib/try-release.sh <version>` does it by hand).

A server's install script downloads a release, which the hand-started
Release workflow publishes; set `WEFT_RELEASES_URL` and `WEFT_RELEASE_VERSION` to use your own builds, with a
`SHA256SUMS` beside them (`sha256sum -- * > SHA256SUMS`). The script checks `SHA256SUMS.sig` against the release key
the control plane was built with before it unpacks anything, so a released control plane installs only releases Weft
signed; one built without a key checks the sums alone, and says so as it starts and with each server it installs
(decision 0189). `self-host.sh` and `install.sh` check it with the key their release wrote into them: with
`WEFT_RELEASES_URL` naming builds of your own, set `WEFT_RELEASE_PUBLIC_KEY` to your key for them too. The release is
unpacked in `/var/lib/weft/releases/<version>/`, and both services start `current` there. When the control plane names
another release, its servers' agents move to it in stages, as they claim work: the canary (1% of servers, at least one), then
10%, then all, each stage once every server it reached has run the release for an hour. An agent takes a release only once Weft's
signature on its `SHA256SUMS` (`SHA256SUMS.sig`) checks against the key it was built with, keeps the release before
it, and goes back to it by itself when the new one will not start three times or cannot reach the control plane. A
server that goes back halts the rollout for its team, servers of several teams for everyone, and `weft agents halt`
does the same at once: every server that took it goes back. A halted release [can be started
again](#a-release-of-weft-breaks-it).
`weft agents rollout` says where it stands, which servers cannot update themselves and what moves each kind of server, and
which serve by a router that did not move to its agent's release (both are the operator's, with `WEFT_TOKEN`; decisions
0069 and 0115). A server behind a proxy that shows a certificate of its own for the releases' address takes releases
once `SSL_CERT_FILE` in `/etc/weft/agent.env` names a file, readable by the `weft` user and root's alone to write, with
that proxy's authority: add the line, then `systemctl restart weft-agent`. The runtime service reads the same line, and
installing Weft on the server again keeps it. An agent that cannot read the file does not start, and its log names it.
The agent's own calls to the control plane go by it too, where Mozilla's authorities refuse the certificate. Whoever
runs that proxy can then read what the control plane sends the server, its apps' variables and its bucket's key among
it, and change what the server runs (decision 2001): name only an authority you trust with that. The agent's log says
once after each start that its calls go by it. The agent's calls to your bucket go by the file in the same way, and its
log says so once as well: whoever runs the proxy can then read your builds, caches, uploaded folders and services'
backups on their way (decision 2226). The control plane's own calls to your bucket do not go by any file: a proxy in
front of the control plane must leave the bucket's certificate as it is. Your own builds are checked as they install, and
update themselves, only when built (the control plane too) with `WEFT_RELEASE_PUBLIC_KEY` (the raw Ed25519 public key,
hex) and their `SHA256SUMS` signed with its private half
(`openssl pkeyutl -sign -rawin -inkey key.pem -in SHA256SUMS -out SHA256SUMS.sig`).

## GitHub sign-in, the GitHub App and webhooks

People sign in with GitHub (decision 0013). Create a GitHub OAuth app whose callback is
`<WEFT_PUBLIC_URL>/v1/auth/github/callback`, give the control plane `WEFT_GITHUB_CLIENT_ID`,
`WEFT_GITHUB_CLIENT_SECRET` and `WEFT_PUBLIC_URL`, and add the team's members by GitHub login with the
operator's token: `weft members add <login>`. The first GitHub account to sign in under that login
is the member from then on, whatever its login becomes. On GitHub Enterprise Server, set
`WEFT_GITHUB_URL` and `WEFT_GITHUB_API_URL` (`https://github.example.com` and `.../api/v3`) as well. A member
then runs `weft login`, signs in in the browser, and the CLI keeps a token of their own (in
`~/.config/weft/credentials.json`), which works for 90 days, then `weft login` makes a new one (decision 0066).
Anyone can sign in with GitHub, but only members get a token, and removing a member stops their token on its next
use. A control plane open to everyone, as the hosted one is, sets
`WEFT_OPEN_SIGN_UP=1`: then someone who signs in and is on no team gets a team of their own, named for their login,
as its first member, and connects their own servers to it (decision 0041). Whoever a member adds there is asked first: they
sign in, see who asked and who is on the team, and join it or start their own, at `<WEFT_PUBLIC_URL>/v1/auth/join`. The
operator's token still adds a member at once. Without `WEFT_OPEN_SIGN_UP`, only people a member adds may act, and they are
members at once. With it, `WEFT_GITHUB_TOKEN` comments on the pull requests of the operator's own team alone: every other
team's comments come from its own installation of the GitHub App (decision 0092).

Private repositories are read through Weft's GitHub App (decision 0045). Register a GitHub App with "Contents:
read", "Metadata: read" and "Pull requests: Read and write" (decision 0092), its webhook at the same URL with the same
secret, subscribed to the push and pull request events (GitHub sends every App its installation events), and its Setup
URL at `<WEFT_PUBLIC_URL>/v1/github/installed` ("Redirect on update" on). As the control plane starts, and once a day
after, it asks GitHub which events the App is subscribed to, and says in its log what it found. Without push, nothing
deploys through the App; without pull request, Weft does not hear of pull requests: turn on what the log names under
"Permissions & events" in the App's settings on GitHub. Give the control plane `WEFT_GITHUB_APP_ID`,
`WEFT_GITHUB_APP_SLUG` (the name in its address) and `WEFT_GITHUB_APP_KEY` (the path of its private key's PEM file),
with GitHub sign-in set up as above. Someone who installs it on their own
account, or on an organisation they are an admin of, comes back through sign-in, and the installation becomes
their team's alone: `weft github repos` lists what it covers. Each build then clones with a token GitHub gives for
that one repository, read-only, for an hour, a push the App delivers deploys only that team's projects, and each
pull request's comment is written with a token that writes that repository's pull requests alone.

Keep that key where the control plane's own user reads it and nothing else does. `/etc/weft` is not that place: once
this server runs apps too, the folder is their user's to enter (`weft`), and not the control plane's:

```sh
sudo install -d -g weft-control-plane -m 0750 /etc/weft-control-plane
sudo install -g weft-control-plane -m 0640 <the key you downloaded>.pem /etc/weft-control-plane/github-app.pem
```

One GitHub App can be both: give it the callback `<WEFT_PUBLIC_URL>/v1/auth/github/callback` as well, and
point `WEFT_GITHUB_CLIENT_ID` and `WEFT_GITHUB_CLIENT_SECRET` at it. Then also give it "Members: Read-only" under
Organization permissions, or `GET /user/memberships/orgs` does not say which organisations the person is an admin
of, and linking an organisation's installation to their team is refused.

Pushes reach the control plane through the webhook described in the guide
([on every push](guide.md#on-every-push-with-a-comment-on-each-pull-request)). The same push event says that a branch was
deleted, which removes its preview 7 days later (decision 0258). A team with neither the App nor a webhook removes one
with `weft previews remove`.

## DNS

Set `WEFT_PLATFORM_DOMAIN` (and `WEFT_PREVIEWS_DOMAIN`) to the zone customer apps use — on the hosted control
plane, `weft.cx` and `preview.weft.cx`. Keep `weft.sh` for the marketing site and `WEFT_PUBLIC_URL` (for example
`https://app.weft.sh`) for the control plane; customer free hosts are never under `weft.sh` (decision 0195).
Each project's production name is `<project>-<scope>.<platform domain>` and each branch's preview
`<branch>--<project>-<scope>.<previews domain>`, with `<scope>` eight characters from the project id. A branch name
that is long, or of two characters, has six more characters after it (`qa-<six>--<project>`; the address a branch of two
had before still answers). The domain check (`POST /api/tools/domain-check` on your control plane, and MCP's `domain_check`)
follows the same two settings: the CNAME it gives ends in your platform domain, and it refuses names under either. While
the control plane publishes no names (below), it gives an A record to your server instead, as `weft domains list` does.

With all apps on one server, two records made by hand where the domain's DNS is kept are enough: `*.<platform domain>`
and `*.<previews domain>`, each an A record with that server's public address. For `WEFT_DOMAIN=apps.example.com` they
are `*.apps.example.com` and `*.preview.apps.example.com`. With more servers a name has to lead to the one that runs its
app, so let the control plane publish the names, in one of the ways below.

Set `WEFT_DNS_LISTEN=0.0.0.0:53` on the control plane and it answers DNS for those domains itself: each name
resolves to the server that runs it (or the team's edge address) as soon as a deploy goes live, and stops
resolving once nothing runs there. Point the domains' NS records at your control planes, named by
`WEFT_DNS_NAMESERVERS` (comma-separated; the host of `WEFT_PUBLIC_URL` by default, and never a name inside the
domains themselves). Only public addresses are published, unless `WEFT_DNS_PRIVATE_ADDRESSES=1` on a network of
your own. It answers for nothing else and looks nothing up for anyone.
`node tools/e2e/resolve.mjs shop-1757ems0.weft.localhost` asks it as a resolver would. If your domains are
Cloudflare zones, set `WEFT_CLOUDFLARE_TOKEN` instead (an API token with Zone → DNS → Edit on them, and nothing
more): the same names go into those zones as DNS-only records whose comment says Weft keeps them, and Weft
never touches a record without that comment. If they are Route 53 hosted zones, set
`WEFT_ROUTE53_ACCESS_KEY_ID` and `WEFT_ROUTE53_SECRET_ACCESS_KEY` (and `WEFT_ROUTE53_SESSION_TOKEN` for a
temporary key) for a key allowed `route53:ListHostedZonesByName`, `route53:ListResourceRecordSets` and
`route53:ChangeResourceRecordSets` and nothing more: each name Weft keeps there has a TXT record beside it that
says so, Weft never changes a name without one, and a name where you have records of your own is left to you
(the control plane's log says which). If they are DigitalOcean Domains (as `weft.cx` is on the hosted plane),
set `WEFT_DIGITALOCEAN_DNS_TOKEN` to a personal access token with the scopes `domain:read`, `domain:create` and
`domain:delete` (optional `WEFT_DIGITALOCEAN_DNS_API_URL` for a stand-in): each name Weft keeps has a TXT mark beside
it the same way Route 53 does. Names are published in one of these places, never two.
Where the control plane publishes names (any of these) and sign-up is closed, the routing table offers the
operator's servers the previews wildcard, `*.<previews domain>`, to prove by DNS-01: a server's agent hands each
challenge's value to the control plane (`PUT /v1/agent/challenges`), which publishes it where the names go,
answers once it is published, and takes it down when asked (`DELETE`). Only `_acme-challenge.<previews domain>` is
taken, and only from a server of the operator's own team; set `WEFT_PREVIEW_WILDCARD=0` to offer it to nobody
(decision 0101).

### Hosted control plane (`weft-sh`) env for `weft.cx`

On the hosted machine, `/etc/weft/control-plane.env` needs at least:

```sh
WEFT_PLATFORM_DOMAIN=weft.cx
WEFT_PREVIEWS_DOMAIN=preview.weft.cx
WEFT_PUBLIC_URL=https://app.weft.sh
WEFT_DIGITALOCEAN_DNS_TOKEN=<token with domain:read, domain:create and domain:delete>
```

`WEFT_PUBLIC_URL` stays on `app.weft.sh`. Do not set `WEFT_DNS_LISTEN`, `WEFT_CLOUDFLARE_TOKEN`, or
`WEFT_ROUTE53_*` beside the DigitalOcean token: names live in one place.

## Previews on a domain of their own

Previews are at `<branch>--<project>-<scope>.<previews domain>` (`WEFT_PREVIEWS_DOMAIN`; self-host keeps it when
it runs again: `... | sudo WEFT_PREVIEWS_DOMAIN=example-previews.dev bash`). A browser keeps cookies by
site, the domain a name is registered under: under one domain, a preview's script can set cookies that the apps, and a
dashboard served there too, are sent. Over HTTPS Weft's own cookies (a preview's sign-in, share link and bypass token,
the dashboard's session) are kept to the host that set them, so none of them can be planted or replaced from another
host (decision 0173), but an app's own cookies are the app's to keep apart. Give previews a domain that nothing else
is served under, as Vercel keeps previews on `vercel.app`, and point its DNS at Weft as the platform domain's is.
Until that domain is on the Public Suffix List (publicsuffix.org), previews still share it with each other; once it
is, each preview is a site of its own: it goes on the list by a pull request to github.com/publicsuffix/list, whose
guidelines ask for proof the domain is yours, takes weeks, and suits a domain only previews will ever use. The
default, `<address>.sslip.io`, is not on the list: every name under sslip.io, anyone's, is one site. The control plane
says as it starts which of these holds: `previews at preview.example.com share a site with example.com ...`, `... a
domain of their own ...` or `... a public suffix ...`.

## Alerts by email

A control plane given an SMTP relay mails each team's alerts (decision 0100): a server gone offline and back, the
servers limit near, production down and back up, and a takedown and its restore, each to the addresses the team named
with `weft alerts add ops@example.com` (or on the Team page's Alerts tab) once someone has opened the link mailed there
and pressed Confirm. `WEFT_SMTP_URL` is the relay, `smtps://user:password@host:465` (TLS from the start) or
`smtp://user:password@host:587` (upgraded with STARTTLS, and refused without it), `WEFT_ALERTS_FROM` the address mails
come from, and `WEFT_SMTP_CA` a file of PEM certificates to trust beside Mozilla's roots, for a relay of one's own. A
team is sent 30 alert mails an hour at most. Without the relay, alerts are in the activity log alone (`weft activity`).
The e2e stack mails through a stand-in (`tools/e2e/smtp.mjs`) that writes each mail to `/tmp/weft-e2e/mail`.

## What the control plane reaches

A control plane can sit behind a firewall that lets out only what it needs (decision 0111). As it starts it logs every
host its settings make it reach, with the port and what for, so the list to allow is the one it prints:

| Host | When | What for |
| --- | --- | --- |
| The database in `WEFT_DATABASE_URL` | Set | What it keeps |
| `github.com:443` (or `WEFT_GITHUB_URL`) | Sign-in is on | People signing in with GitHub |
| `api.github.com:443` (or `WEFT_GITHUB_API_URL`) | Sign-in, Weft's GitHub App or `WEFT_GITHUB_TOKEN` | Who signed in, private repositories, pull request comments, which events the App is sent |
| `api.digitalocean.com:443`, `api.hetzner.cloud:443`, `api.vultr.com:443` | Always | Servers in a team's own cloud account |
| `api.vercel.com:443` | Always | Projects imported from Vercel |
| `api.cloudflare.com:443` or `route53.amazonaws.com:443` | Names published there | Weft's names in DNS |
| The relay in `WEFT_SMTP_URL` | Set | Alerts by email |
| `api.stripe.com:443` | Stripe's keys set | Billing |
| `webrisk.googleapis.com:443` | `WEFT_WEB_RISK_KEY` set | Apps' addresses checked against Web Risk |
| `us.i.posthog.com:443` (or `WEFT_POSTHOG_HOST`) | `WEFT_POSTHOG_KEY` set | Product analytics, and with `WEFT_POSTHOG_LOGS=1` the control plane's own log lines |
| `WEFT_DOMAIN_RESOLVER`, or the first nameserver in `/etc/resolv.conf`, port 53 | Always | Custom domains looked up |

Each is reached at its own host alone: a redirect to anywhere else is never followed, so a key sent there goes no
further. Those reached over HTTPS go through the proxy in `HTTPS_PROXY` where one is set.

### Behind a proxy with a certificate of its own

Some networks open every HTTPS connection and show a certificate of their own. Once you name that proxy's authority
(decision 2228), the control plane takes these vendors' certificates from it:

- GitHub's, for sign-in, Weft's GitHub App and pull request comments
- Cloudflare's, Route 53's or DigitalOcean's, where it publishes Weft's names in DNS
- DigitalOcean's, Hetzner's and Vultr's, for servers in a team's own cloud account
- Stripe's, for billing, and Vercel's, for projects imported from there
- Web Risk's, for checks of apps' addresses, and PostHog's, for analytics, errors and its own log lines

**Name only an authority you trust with every team on this control plane.** Whoever runs that proxy can read the codes
people sign in with, the GitHub app's secret, people's and the App's tokens, your DNS key and teams' cloud tokens, your
keys for Stripe and Web Risk, and the Vercel token of whoever imports a project. They can change the answers too, so who
GitHub says is signing in and what Stripe says is paid.

Put the authority behind a copy of the system's bundle (Debian's and Ubuntu's is below), in a file that the
`weft-control-plane` user can read and only root can write. Not in `/etc/weft`, which that user cannot enter once this
server runs apps too, nor in `/root` or `/home`, which the service cannot see:

```sh
sudo install -d -g weft-control-plane -m 0750 /etc/weft-control-plane
cat /etc/ssl/certs/ca-certificates.crt proxy.crt | sudo tee /etc/weft-control-plane/authorities.pem > /dev/null
sudo chmod 0644 /etc/weft-control-plane/authorities.pem
echo SSL_CERT_FILE=/etc/weft-control-plane/authorities.pem | sudo tee -a /etc/weft/control-plane.env > /dev/null
sudo systemctl restart weft-control-plane
```

The public authorities have to be in it: calls to these vendors try Mozilla's first and the file only where those refuse,
but webhooks, uptime checks and custom domains' certificates are checked against the file alone. Make it again when the
system's bundle changes. A file that yields no certificate stops the control plane's start. It logs the file as it starts,
and warns once when a call to a vendor first needed it.

Teams' buckets do not go by the file, so the proxy must leave their certificates as they are. The mail relay's authority goes in `WEFT_SMTP_CA`, and a server's agent
has [a line of its own](#releases-and-agent-updates).

The addresses teams name (their buckets' endpoints, their servers over SSH, their productions, which it checks from
outside once a minute, and their custom domains, whose certificates it checks) are reached only at public addresses,
and directly, never through a proxy that would be judged in their place, so nothing a team types can point the control
plane at the network it runs on (decision 0111). On a network of your own, `WEFT_STORAGE_PRIVATE_ENDPOINTS=1` lets buckets be at private addresses (a
MinIO beside the control plane), `WEFT_SSH_PRIVATE_ADDRESSES=1` servers, and `WEFT_DNS_PRIVATE_ADDRESSES=1` custom
domains.

On DigitalOcean, a droplet's resolver answers from the VPC's own view, where `*.digitaloceanspaces.com` in the
same region resolves to private `10.x` addresses, which the control plane refuses as not public. Give a control
plane there a public resolver, such as `1.1.1.1` or `8.8.8.8`, in `/etc/resolv.conf`.

## How much the API takes

Every control plane holds each caller of its API to a rate (decision 0184), counted alone by each control plane:

| Setting | Whose calls | By default |
| --- | --- | --- |
| `WEFT_API_LIMIT` | each person (their sessions and personal tokens together) and each agent token | 1200/60 |
| `WEFT_TEAM_API_LIMIT` | each team's people and agent tokens together | 6000/60 |
| `WEFT_APP_API_LIMIT` | each app's own key | 6000/60 |
| `WEFT_SERVER_API_LIMIT` | each server's agent | 6000/60 |

Each is requests in seconds (`1200/60`) or `off`; a value it cannot read stops the control plane as it starts, naming
the setting, and the first lines it prints say what it takes. A call over its rate is answered `429` with
`Retry-After`; the CLI exits 9, and an agent waits and sends the call again, for up to a minute in all. The operator's
token is never held back. Requests that name no caller (sign-in, webhooks, `/report`) are not counted: a flood of those
is for what sits in front of the control plane.

## The control plane's own log lines in PostHog

With `WEFT_POSTHOG_KEY` set, an answer of 500 or more is an error in your PostHog project, which says where it failed and
never why. The control plane's log says why, in a line with the same request id. To read those lines in PostHog too, set
beside the key, and restart the control plane:

| Setting | What it does | By default |
| --- | --- | --- |
| `WEFT_POSTHOG_LOGS` | `1` sends the control plane's own log lines to PostHog Logs, at `WEFT_POSTHOG_HOST` with the same key; `0` sends none | `0` |
| `WEFT_POSTHOG_LOGS_LEVEL` | The least serious lines that are sent: `error`, `warn` or `info` | `warn` |

Any other value stops the control plane as it starts, naming the setting, and so does `1` without a key. Its first lines
say whether log lines are sent, where and from which level. To turn it off, take `WEFT_POSTHOG_LOGS` away and restart.
What the control plane writes to standard error is the same either way.

**From an error to its lines.** Open the error in PostHog, copy its `request_id`, and look for log lines whose attribute
`request_id` is that. The line "a request failed" has why in `error`.

**What is sent** of each line (decision 0252):

| Field | What it holds |
| --- | --- |
| Time and level | When it was written, and `INFO`, `WARN` or `ERROR` |
| Body | What the line says, cleaned |
| `module` | The part of Weft's code that wrote it |
| `request_id` | The request it was written for, if it was for one |
| `service.version`, `service.name`, `product` | The control plane's release, `weft-control-plane` and `weft` |
| `project`, `revision`, `deployment`, `server`, `webhook`, `delivery`, `id` | Weft's ids of what it is about |
| `team` | The id the team's events go under, such as `anon_8259e12ba6d5fdb502b15dd7`: [a query](#a-hosted-control-plane) finds whose it is |
| `method`, `route`, `status`, `code`, `kind`, `event`, `outcome`, `loop` | Which call or step it was. The route is its pattern, never the path as asked |
| `attempt`, `attempts`, `seconds`, `bytes`, `rows`, `left_out` | Counts |
| `error` | Why it failed, cleaned |

Cleaned means that what stands in quotes, URLs, email and IP addresses, hosts' names, teams' own ids and anything that
looks like a key are replaced by a word such as `[quoted]` or `[team]`.

**What is never sent:** what customers' apps, builds and one-off commands print; why a build failed and what else an
agent reports, its version too; the names of projects, repositories, branches, domains and people in fields of their
own; lines of the libraries Weft is made with; and lines of the agent and the router on a server whose team has not
turned them on.

**What is left of the risk.** The control plane holds every team's credentials, and an error's text can quote what it
failed on. A short value that is not in quotes and looks like a plain word passes: `password is hunter2`. That is why it
is off unless you turn it on.

**When PostHog is slow or down**, nothing waits for it. Up to 1,024 lines are held; a line past those, and a batch that
PostHog does not take, are dropped and not sent again. Standard error then says how many and why, at most once a minute.
They are still in the control plane's own log.

**The lines of Weft's agent and router on a server** say why a deploy or a freeze went wrong there. Every server is off
until its own team turns it on:

```sh
weft servers weft-logs srv_1 on     # says what is sent, what is not, and to whom
weft servers weft-logs srv_1 off    # holds from the next batch on
weft servers list                   # says under each server that is on that it is
```

- They are the lines of those two programs, from the level of `WEFT_POSTHOG_LOGS_LEVEL`, and go through the control plane,
  which cleans them as its own: no server is given your PostHog key. In PostHog `service.name` is `weft-agent` or
  `weft-router`, and `server` is the server's id.
- Never sent are apps' logs, build output, variables, request paths and visitors' addresses. What is left of the risk is as
  above: a plain word that a line of Weft's holds outside quotes passes.
- `on` is refused while `WEFT_POSTHOG_LOGS` is not `1`. `off` always works. Should you take the setting away, nothing is
  sent, and a server that was on is on again once you put it back.
- The agent sends the time, level, module and message of each line, and of its fields only ids, numbers, fixed words and
  `error`: which job it was about, never why a build failed. It cleans them on the server, before they leave it. Lines of
  the libraries it is made of are never sent, nor any of the runtime service beside it, which runs as root.
- It sends nothing until the control plane has asked for it, nor anything from before that. Told to stop, it lets go of
  what waited.
- No app and no deploy waits for it. Up to 1,024 lines wait in memory, never on disk; a line past those, one over 16 KB,
  and a batch that the control plane does not take within 10 seconds are dropped and not sent again. The agent's journal
  (`journalctl -u weft-agent`) has every line, and says how many were dropped and why, at most once a minute.
- The router holds no key and calls nobody: it hands its lines to the agent beside it, over a socket in the agent's data
  folder that is there only while the server is on (`/var/lib/weft/lines.sock`). They say, for example, that an app did not
  answer, with the ids of the project and the revision. The router leaves out hosts, paths and addresses that stand in
  fields of their own, and a route's pattern; the agent cleans the rest as it does its own. No line holds a query, a
  cookie, a header or what an app answered.
- No visitor waits for a line either. The router's lines have 1,024 places of their own in the agent and go 100 every five
  seconds, so they take no place from the agent's. One that the agent has no room for, or that no agent is there to take,
  is dropped. The router's journal (`journalctl -u weft-router`) has every line, and says how many were dropped and why, at
  most once a minute.
- A server whose agent or router is older sends none of that program's lines until it has taken a newer release.
- Any member of the team may turn it on or off. So may the operator's token, for the servers of the team it acts for and no
  other team's. An agent's token may not. `weft activity` says who did it, for which server, and which way.

## A hosted control plane

What the operator of a control plane open to everyone (as weft.sh's is) turns on. Each is off when unset.

A hosted control plane given `WEFT_POSTHOG_KEY` sends product analytics to PostHog (decision 0028): every
operation by its contract id, and the funnel's sign-in (with the site's UTM and referrer), first server and
live URL, by team and never by person. Without the key nothing is sent anywhere.

PostHog knows a team by an id that says nothing of who it is, such as `anon_8259e12ba6d5fdb502b15dd7`: `anon_` and the
first 24 hexadecimal characters of SHA-256 over a key and the team's own id. The key is made once, with the database, and
kept in its table `analytics_key`. A change of `WEFT_SECRET_KEY` changes no id. Whoever has the key can work out whose an
id is, so treat it as a secret. A control plane given `WEFT_POSTHOG_KEY` that cannot read it does not start, and says why.
To find a team's id, for one team or to filter your own out, ask the database for each team beside its id:

```sql
SELECT DISTINCT team, 'anon_' || left(encode(sha256(convert_to(key || team, 'UTF8')), 'hex'), 24) AS posthog_id
FROM members, analytics_key ORDER BY team;
```

Events sent by a release from before these ids stay under the team's own id, and are not joined with the new ones.

A hosted control plane given Stripe's keys bills each team for its plan (decision 0087): `WEFT_STRIPE_SECRET_KEY`,
`WEFT_STRIPE_WEBHOOK_SECRET` (the signing secret of a webhook endpoint made in Stripe's Dashboard at
`{WEFT_PUBLIC_URL}/v1/webhooks/stripe`) and `WEFT_STRIPE_PRICE`, a monthly price by connected servers ($5.00 for the
first two, $3.00 for each after, as graduated tiers the control plane checks as it starts). A team has one app live for free, and may delete it for another; past that, new deploys and a third server
wait for a card. `weft billing` says where the plan stands, `weft billing checkout` prints a link to pay at and
`weft billing portal` one to Stripe's own portal; the dashboard has the same on the Team page's Plan tab. Stripe's
checkout page offers a promotion code field, so a team can type a code for a coupon the operator made in Stripe, such as
one for 100% off, or give it first (`weft billing checkout --promo-code <code>`). Without the
keys nobody is billed, and a self-hosted control plane never is. The webhook reads each checkout session and
subscription it is sent, and credits whoever referred a team when that team first pays, so its endpoint sends
`checkout.session.completed`, `customer.subscription.created`, `customer.subscription.updated`,
`customer.subscription.deleted` and `invoice.paid` (the control plane lists them as it starts). As the control plane
starts, and once a day after, it reads Stripe's list of endpoints. Which of these the one at that address does not send
it adds there by itself when its key may, leaves every other as it is, says so in its log, and looks again ten minutes
later. That there is no endpoint there, that it is disabled or that there are several is for you to put right: the log
says what to set, and billing goes on whatever it finds. A restricted key needs "Webhook Endpoints, Event Destinations:
Read" for the check, as Stripe's Dashboard calls it, and "Webhook Endpoints, Event Destinations: Write" to add events;
without Read, the log says so. Write is optional. A reason to leave it out: a key with it can make an endpoint that is
sent any event of the account. Without it, Weft names in its log the events to add by hand.

Should Stripe's word of a payment never arrive, the control plane finds it by itself: it asks Stripe about each referred
team that has not paid yet about once a day, however often it is started again, and credits whoever referred one that has,
also for payments missed long ago. So a missed payment is made up for within about a day. A restricted key needs Read on Invoices
for it, and Read on Customers, which covers their balance too (`invoice_read` and `customer_read` in Stripe's API
permissions reference). Giving the credit takes Write on Customers, which includes Read. What Stripe refuses is in the
control plane's log, with what the key needs, and is asked for again a day later.

Stripe's account needs a business name before Checkout opens, and its customer portal's settings saved once before a
portal link does. The e2e stack runs one against a stand-in for Stripe with
`WEFT_E2E_STRIPE=1 tools/e2e/up.sh` (`tools/e2e/stripe.mjs`), and `tools/stripe-test.sh` runs the whole plan against
Stripe itself with a test mode key and Stripe's CLI.

A hosted control plane holds back what free subdomains attract with three settings, each off when unset (decision
0088). `WEFT_SIGN_UP_MIN_ACCOUNT_DAYS=30`, beside `WEFT_OPEN_SIGN_UP=1`, gives a team of their own only to someone
whose GitHub account is at least that many days old; anyone younger is told how long to wait, and may still join a team
that asks them. `WEFT_PROJECTS_PER_DAY` and `WEFT_SERVERS_PER_DAY` are how many projects and servers each team
may add in any 24 hours: what was added counts for those 24 hours whether or not it is still there, and the next is
refused with exit code 9, saying when it can be added. Servers the autoscaler adds are not counted.

On a control plane open to sign-up, anyone can report an app by its address, with no account, at `/report` (a form,
or JSON from a program); reports of one app for one reason count as one, and an address the control plane does not
serve is refused (decision 0089). The operator reads them with `weft abuse`, takes a project down with
`weft abuse takedown <address> --reason "..."` (its names leave DNS and its servers stop serving it within a minute,
deploys are refused, its background jobs wait, its team sees why and cannot delete it) and puts it back with
`weft abuse restore <team>/<project>`. A project name that reads like a brand's sign-in page (`paypal-login`) is
refused. Given `WEFT_WEB_RISK_KEY`, a Google Cloud key for the Web Risk API, each production's address is asked about
every half hour in its first week and daily after, and one Google lists as phishing, malware or unwanted software is
taken down at once; one the operator restored is left alone. Web Risk bills each lookup past its free tier to the
key's project. The e2e stack runs it against a stand-in with `WEFT_E2E_WEB_RISK=1 tools/e2e/up.sh`
(`tools/e2e/webrisk.mjs`).

`WEFT_DEMO=1` gives the control plane a demo team beside the real ones (decision 2431): made-up sample data in Weft's own
code, which anyone may look at without signing in, and in which nothing can be changed. The sign-in page then leads to it
("Look around the demo", decision 2439). It reads no team's data and
writes none. The control plane says as it starts that the demo is on. Each visitor's address may ask it 300 times a
minute, so behind a proxy name that one (`WEFT_TRUSTED_PROXIES`), or all visitors share those. Unset, `0` or `false`,
there is no demo; any other value than `1` or `true` stops the control plane as it starts, naming the setting.

One person without a GitHub account, such as a marketplace's reviewer, can be given an email and a password for that demo
(decision 2432). No page asks for them yet. The control plane is given the password's Argon2id digest, never the password.
Make a password and its digest on the server, with nothing of either in your shell's history:

```sh
openssl rand -base64 24 | tee /dev/tty | weft-control-plane digest-password   # the password, and then its digest
```

For a password of your own, 16 characters to 256 bytes, never write it as an argument, which other programs can read:

```sh
IFS= read -rs PASSWORD && printf '%s\n' "$PASSWORD" | weft-control-plane digest-password; unset PASSWORD
```

Put both in `/etc/weft/control-plane.env`, the digest between single quotes, and restart the control plane:

```sh
WEFT_DEMO_REVIEWER_EMAIL=reviewer@example.com
WEFT_DEMO_REVIEWER_DIGEST='$argon2id$v=19$m=19456,t=2,p=1$<salt>$<hash>'
```

systemd leaves a `$` in an `EnvironmentFile` as it is, with the quotes or without. A shell does not: unquoted or between
double quotes it takes `$argon2id` and each `$` after it for variables, and leaves a broken digest, so there the single
quotes are needed. The control plane does not start with one setting without the other, an email with no `@` or anything
but an Argon2id digest, and names the setting without repeating its value. A digest made by another Argon2 tool is good
too, if checking it takes at most 64 MiB (`m=65536`) and 16 passes. Two are checked at once, so set aside twice that memory.
To change the password, put a new digest there and restart.

## When something goes wrong

What to do when something breaks, and what keeps working while it is. Commands said to be the operator's take the
token in `/etc/weft/token` (`export WEFT_API_URL=<the control plane> WEFT_TOKEN=<that token>`); the rest take a
member's. On a server, Weft runs as the services `weft-agent` and `weft-router`, and `weft-control-plane` where the
control plane runs: `systemctl status weft-agent` says whether one runs, `journalctl -u weft-agent -n 200` what it
said last, and systemd starts each again whenever it stops.

### A deploy breaks production

`weft rollback <project>` puts production back on the deployment it served before, and `weft promote <project> <id>` on
any ready one, without building anything where the server still has that deployment's build (a preview is built again as
production's first). Where it does not, visitors
go on getting the broken one until it is built again: `weft deployments list <project>` says so. Production then stays put until
someone promotes ([going back](guide.md#going-back)). `weft uptime <project>` says whether production answers from
outside, and when it went down.

### A release of Weft breaks it

Run the self-host script again with `WEFT_VERSION` naming the release before
([upgrading, and going back](#upgrading-and-going-back)): the control plane, and this server's agent and router, go back
to it with every visitor answered. A control plane run some other way goes back the same way: start the release
before's `weft-control-plane` with the same settings and database.

If only servers' agents misbehave on a new release, `weft agents rollout` (the operator's) says which release they are
moving to and how each server that took it is doing, and `weft agents halt` stops it: no server takes it from then
on, and each that did goes back to the release it ran before. A server whose agent will not start the new release
three times, or cannot reach the control plane on it, goes back by itself and halts the rollout too, unless it was the
control plane that was away: that server is offered the release again. A halted rollout stays halted, through
restarts too, until the control plane names another release, as it does once it is upgraded to one. To start the same
release again, once you know why it was halted, have the control plane name the release before (`WEFT_RELEASE_VERSION`,
or the self-host script run with it), wait until a server has called in, and name this one again: it goes out afresh,
the canary first.

### The control plane is down

`weft` exits with code 7, "cannot reach the control plane", and the dashboard does not load. Every server goes on
serving what it served, from the routing table it last had, and a preview still opens to whoever signed in to it
before, and to nobody new. What needs the control plane waits for it: deploys, sign-ins, changes to who may open a
preview, moves between servers, alerts. Each agent keeps calling, and carries on where it was once one answers.

On its server, `systemctl status weft-control-plane` and `journalctl -u weft-control-plane -n 200` say why it stopped.
It needs its database (`systemctl status postgresql`, where the self-host script installed it). If it stopped on a new
release, go back a release (above).

Where the control plane answers DNS itself (`WEFT_DNS_LISTEN`, [DNS](#dns)), the platform's names resolve only while a
control plane answers: its records last 60 seconds in a resolver, so apps go on serving and visitors stop finding them
by name about a minute after the last control plane stops. Run two, on two machines, and name both in
`WEFT_DNS_NAMESERVERS`, or publish the names in Cloudflare, Route 53 or DigitalOcean Domains, whose records stay while the control plane is
away. Custom domains point at servers by records of their own and are not affected, and neither are the default
`sslip.io` names.

### The team's bucket stops answering

`weft storage show`, the Servers page and `weft servers diagnose <id>` read "Degraded", with each server that cannot
reach the bucket, since when, and why. Those servers keep serving from their own disks and hold the builds they make
there, sending each to the bucket once it answers again; until then a server that lacks a build makes it again from
its commit. A server reads the bucket as back within about 80 seconds of its answering again. A refusal names the
permission the key lacks: give the key that permission, or a new key with `weft storage connect` (see below).

### A server goes offline

A server whose agent has not called for a minute reads offline: the team's activity log says so once (`weft activity`),
and once more when it is back, and so does each address that confirmed for alerts. A server that cannot reach the
control plane is often still serving, so while its router answers, its apps keep their last state and deploys to it
wait until it is back. Once its agent has been quiet half a minute and its router answers nothing from outside either,
it has failed (decision 0177): its apps start at once on the team's other servers that have room, one at a time, each
told in the activity log, and Weft's names for them point there within seconds. A production a custom domain reaches
by the failed server's address starts elsewhere too, and its entry says which record to point where. An app no other
server has room for waits, counted by the autoscaler as one waiting for a server. The entry that says the server went
offline says which of these became of its apps. `weft servers diagnose <id>` bundles what Weft knows of it.

On the server, `systemctl status weft-agent weft-router` and their journals say what stopped. An agent that says it
`cannot read its routing table` is older than its control plane: its apps serve on as they were, and it takes the release
the control plane runs by itself, or by the install command run again where it cannot. A server that restarts
starts both again and serves its apps as before. To move its apps to the team's other servers while it still serves,
`weft servers drain <id>` moves them one at a time with no request failing; `weft servers undrain <id>` stops it. A
drain needs the server's agent to take part; a server that never comes back has failed, and its apps have started
elsewhere without it. A failed server that comes back finds them gone: its agent stops what it still ran of them, and
it takes new apps again. What an app wrote to its own folder there stays on that server alone (decision 0082).

### A server's disk fills

Each agent keeps a floor of free space on the disk its data folder is on (decision 0185): a tenth of the space and a
twentieth of the inodes, which the first lines it prints say. `WEFT_DISK_FLOOR` sets the space's, a percent from 1 to
50 (the inodes' is half of it, at least 1): add it to `/etc/weft/agent.env`, which installing Weft on the server again
writes afresh (all but `WEFT_PUBLIC_ADDRESS` and `SSL_CERT_FILE`), naming the settings it left out so that you can add
them again, and `systemctl restart weft-agent`. A value it cannot read stops the agent as it starts, naming the
setting. It holds 1 MiB of the disk in `disk-reserve` in its data folder, let go of so that what it records as it stops
an app is written even on a full disk.

Under the floor, the agent first prunes buildah's stores (`image-builds` in its data folder) of the images earlier
Dockerfile builds left unused, keeping each project's latest image and the base images those are made from (decision
0192), and removes the other base images, the one unused longest first, until there is room (decision 0220). Then it
removes the builds over an hour old that nothing routes or runs, oldest first, each with its variables and its log, and
then, if the disk is still short, stops the app that wrote most since it last looked:
`journalctl -u weft-agent` says which, `weft logs <project>` and its deployment say why, and its visitors are answered
503. What it wrote stays in its build's folder, `/var/lib/weft/builds/<project id>/<revision>` as the journal names
them. Until there is room again
nothing builds or starts on the server, and each deploy to it fails saying how much of its disk is free; the apps still
running go on serving. Once there is room, a deploy starts the project's new deployment; the stopped one stays stopped,
across restarts of the agent, and is forgotten once nothing routes it. A build, `weft run` or cron already running when
the disk crosses the floor runs on to its time limit.

An agent that Weft's script did not install, run as root or from a home outside its data folder, leaves the one store
all Dockerfile builds shared before decision 0220 where it is: clear it once, as that agent's user, with
`buildah rmi --all`, which takes what anyone built there by hand too.

### A certificate is not issued

`weft domains list <project>` says where each custom domain stands: still waiting for its record, pointing somewhere
else, or pointing here with no certificate served yet. The router asks Let's Encrypt for one by HTTP-01, so the name
must resolve to the server and port 80 must reach it; `weft servers diagnose <server>` and `journalctl -u weft-router`
say what it waits for or what the authority answered. A name that leads to another server is asked for once an hour, and
within half a minute of leading here.
Let's Encrypt issues five certificates a week for the same names, and a preview whose wildcard was refused gets one of
its own and the wildcard is asked for again an hour later ([the guide](guide.md#domains-and-https)).

### A secret has leaked

| What leaked | What to do |
| --- | --- |
| A person's token (from `weft login`, or an MCP client's) | `weft tokens list` names each token's owner; `weft tokens revoke <id>` stops it on its next use. `weft members remove <login>` stops every token and browser session of someone who leaves |
| An agent token | `weft tokens revoke <id>` |
| A preview bypass token | `weft bypass list <project>`, then `weft bypass revoke <project> <id>` |
| A share link | `weft share-links list <project>` shows each link, who made it and until when, and the project's logs name the link each visitor came in by; `weft share-links revoke <project> <id>` (or Revoke beside it on the project's Access tab) stops that one within seconds, in browsers that already opened it too. `weft access deny <project> share-links` stops every link at once, those made before links had ids too (decision 0186) |
| Weft's SSH key for a server | Weft gives it up by itself once the server's agent has called in after the install, unless the server was connected or installed with `--keep-key`, or connected before Weft did so (decision 0251); `weft servers list` says where it holds one. `weft servers rotate-key <id>` puts a new key on and takes the old one off; `weft servers revoke-key <id>` takes it off and forgets it. The agent carries on over its own connection |
| A server's own key (`/var/lib/weft/server-key` on the server) | Alone it opens nothing: every call with it must be signed by the key pair its agent made (`call-key`, beside it), and the control plane logs each call that is not. If both files were taken, install the server again (one Weft made in a cloud account is replaced by a new one): its agent makes a new key pair, which the new install's first call binds, and the old pair opens nothing from then on. `weft servers remove <id>` stops both at once (decisions 0180, 0181) |
| A whole server was broken into, or was never yours to keep | `weft servers remove <id>` stops its key and hands it nothing more. What it was handed before still works, so replace each: the bucket's key, which the removal names, as below; the value of each variable of the apps it ran, at its source and with `weft env set`; and those apps' own keys with `weft app-key rotate <project>` |
| A cloud account's token | Make a new token at the provider, in the same account and, on Hetzner, the same project, `weft clouds connect` again with it (how the account is scaled is kept), then delete the old one there. A token that does not see the servers Weft made is refused |
| The bucket's key | Make a new key at the provider, `weft storage connect` again with it, then delete the old one there |
| The operator's token, or `WEFT_AGENT_TOKEN` | Write a new value (`openssl rand -hex 32`) in `/etc/weft/control-plane.env`, and the operator's in `/etc/weft/token` too, then `systemctl restart weft-control-plane`: apps keep serving while it restarts. An agent started by hand with `WEFT_AGENT_TOKEN` is started again with the new one; servers Weft installed call in with keys of their own |
| The demo reviewer's password, or its digest | Make a new password and its digest ([A hosted control plane](#a-hosted-control-plane)), put the digest in `/etc/weft/control-plane.env` as `WEFT_DEMO_REVIEWER_DIGEST` and restart the control plane. It opens the demo's made-up samples and no team |
| GitHub's OAuth secret, the GitHub App's key or the webhook secret | Make a new one in the app's settings on GitHub, put it in `/etc/weft/control-plane.env` (the App's key is the file `WEFT_GITHUB_APP_KEY` names), restart the control plane, then delete the old one on GitHub |
| A key the operator gave the control plane (SMTP, Stripe, Web Risk, PostHog, Cloudflare, Route 53) | Make a new one with its provider, put it in `/etc/weft/control-plane.env`, restart the control plane, then delete the old one |
| An app's own key (`WEFT_TOKEN` in an app) | Production's reaches only its own project's background jobs and files, and a preview's reaches neither (decisions 0057, 0058). `weft app-key rotate <project>` refuses production's at once and deploys production again with a new one; `weft app-key show <project>` says when production holds it (decision 0187) |
| `WEFT_SECRET_KEY` | It seals every secret Weft keeps and signs every server's and app's key. Change it ([Changing the secret key](#changing-the-secret-key)): once the change ends, the old key opens and signs nothing Weft holds. A copy of the database taken before then still opens under it, so treat it as a leak of each secret in the database as well, and replace each at its source as above |

### A Node build stops on `libatomic.so.1`

A build log that says `node: error while loading shared libraries: libatomic.so.1: cannot open shared object file`
comes from a server installed before Weft put `libatomic1` on every server: builds see the server's own libraries,
and Node 25 and later from nodejs.org link `libatomic.so.1`, which a stock Ubuntu or Debian server lacks. Install the
server again (`weft servers install <id>`, or its install script), which installs `libatomic1` with the rest and
leaves its apps serving, or run `apt-get install -y libatomic1` on it; one Weft made in a cloud account is
replaced by a new one. Then deploy again.
