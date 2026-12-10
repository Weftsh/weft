# Self-hosting Weft

Run the whole platform, control plane included, on servers of your own. Using Weft once it runs is in the
[guide](guide.md), and the shortest way in is the [quick start](../README.md#quick-start).

## One command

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

## From the source

From the source, everything runs on one machine: the control plane, an agent that builds deploys, and the router that serves
them over plain HTTP on `127.0.0.1`. The control plane keeps its data in memory unless you set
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

## Releases and agent updates

Releases are made by the Release workflow, started by hand, on a commit the heavy suites have passed: the vercel.json
corpus deployed as well as before, an upgrade from the two releases before it, and the PRD's load targets met
(decision 0174). Every file in one has a provenance attestation
(`gh attestation verify <file> --repo Weftsh/weft` names the commit and the workflow run that built it), and the
release's SBOM lists every dependency, Rust and JavaScript. Its `SHA256SUMS` is signed with Weft's release key, which
every agent checks before it takes the release (decision 0069): the workflow needs the `WEFT_RELEASE_SIGNING_KEY`
secret (an Ed25519 private key, PEM, `openssl genpkey -algorithm ed25519`) and the `WEFT_RELEASE_PUBLIC_KEY` variable
(its raw public key in hex, `openssl pkey -in key.pem -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n'`),
and refuses to start without them.

A server's install script downloads a release, which the hand-started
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

## GitHub sign-in, the GitHub App and webhooks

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

Private repositories are read through Weft's GitHub App (decision 0045). Register a GitHub App with "Contents:
read", "Metadata: read" and "Pull requests: Read and write" (decision 0092), the push, pull request and installation events sent to the same webhook URL with the
same secret, and its Setup URL at `<WEFT_PUBLIC_URL>/v1/github/installed` ("Redirect on update" on). Give the
control plane `WEFT_GITHUB_APP_ID`, `WEFT_GITHUB_APP_SLUG` (the name in its address) and `WEFT_GITHUB_APP_KEY` (the
path of its private key's PEM file), with GitHub sign-in set up as above. Someone who installs it on their own
account, or on an organisation they are an admin of, comes back through sign-in, and the installation becomes
their team's alone: `weft github repos` lists what it covers. Each build then clones with a token GitHub gives for
that one repository, read-only, for an hour, a push the App delivers deploys only that team's projects, and each
pull request's comment is written with a token that writes that repository's pull requests alone.

Pushes reach the control plane through the webhook described in the guide
([on every push](guide.md#on-every-push-with-a-comment-on-each-pull-request)).

## DNS

Set `WEFT_DNS_LISTEN=0.0.0.0:53` on the control plane and it answers DNS for the platform and previews domains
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

## Previews on a domain of their own

Previews are at `<branch>--<project>.preview.<domain>` unless `WEFT_PREVIEWS_DOMAIN` names another domain (self-host
keeps it when it runs again: `... | sudo WEFT_PREVIEWS_DOMAIN=example-previews.dev bash`). A browser keeps cookies by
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
| `api.github.com:443` (or `WEFT_GITHUB_API_URL`) | Sign-in, Weft's GitHub App or `WEFT_GITHUB_TOKEN` | Who signed in, private repositories, pull request comments |
| `api.digitalocean.com:443`, `api.hetzner.cloud:443`, `api.vultr.com:443` | Always | Servers in a team's own cloud account |
| `api.vercel.com:443` | Always | Projects imported from Vercel |
| `api.cloudflare.com:443` or `route53.amazonaws.com:443` | Names published there | Weft's names in DNS |
| The relay in `WEFT_SMTP_URL` | Set | Alerts by email |
| `api.stripe.com:443` | Stripe's keys set | Billing |
| `webrisk.googleapis.com:443` | `WEFT_WEB_RISK_KEY` set | Apps' addresses checked against Web Risk |
| `us.i.posthog.com:443` (or `WEFT_POSTHOG_HOST`) | `WEFT_POSTHOG_KEY` set | Product analytics |
| `WEFT_DOMAIN_RESOLVER`, or the first nameserver in `/etc/resolv.conf`, port 53 | Always | Custom domains looked up |

Each is reached at its own host alone: a redirect to anywhere else is never followed, so a key sent there goes no
further. Those reached over HTTPS go through the proxy in `HTTPS_PROXY` where one is set.

The addresses teams name (their buckets' endpoints, their servers over SSH, their productions, which it checks from
outside once a minute, and their custom domains, whose certificates it checks) are reached only at public addresses,
and directly, never through a proxy that would be judged in their place, so nothing a team types can point the control
plane at the network it runs on (decision 0111). On a network of your own, `WEFT_STORAGE_PRIVATE_ENDPOINTS=1` lets buckets be at private addresses (a
MinIO beside the control plane), `WEFT_SSH_PRIVATE_ADDRESSES=1` servers, and `WEFT_DNS_PRIVATE_ADDRESSES=1` custom
domains.

## A hosted control plane

What the operator of a control plane open to everyone (as weft.sh's is) turns on. Each is off when unset.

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
