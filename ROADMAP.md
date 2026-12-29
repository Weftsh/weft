# Roadmap

Where Weft Deploy stands against its plan, phase by phase, and what is left. It changes as the work does; what has
shipped is in the [changelog](CHANGELOG.md). How it is kept: [decision 0110](docs/decisions/0110-changelog-roadmap-cla-openapi.md).

## Phases

Each phase ends at a gate: the thing that must be true before the next one starts.

| Phase | What it holds | Gate | Where it stands |
| --- | --- | --- | --- |
| 0. Spikes | Checkpoint and restore on small servers, SSH install and an outbound agent, functions, the lifecycle and agent-update models | Wake under 2 s at p95, or a spin-down fallback chosen | Built: snapshots with CRIU where the server allows them, a fresh start where not ([0052](docs/decisions/0052-snapshots-of-frozen-apps.md)) |
| 1. Core deploy | Control plane, SSH install, agent, router, domains, TLS, the contract, CLI, GitHub App, builds on customer servers | A server connected to a live URL in under 5 minutes | Built; run end to end by hand ([e2e](docs/e2e.md)) |
| 2. Previews and lifecycle | Protected previews, freeze and wake, rollback, logs, the dashboard, MCP, the agent skill, bring-your-own S3 | Every v1 scenario green | Built; every scenario in `specs/features` runs in CI, or every night where it needs machines of its own ([0243](docs/decisions/0243-the-heavy-suites-run-every-night.md)); the one against Stripe itself waits for its key (#143, below) |
| 3. Hosted beta | Per-server billing, managed DNS, signed staged agent updates, autoscaling on DigitalOcean, Hetzner and Vultr, self-hosting | 30 days on staging with chaos runs passing | Built and released; the hosted Weft is live at [app.weft.sh](https://app.weft.sh) |
| 4. GA | External pentest, upgrade tests from two releases back, docs and llms.txt, replicas across servers, launch | Launch | Docs and llms.txt, the upgrade test from two releases back, going back a release in one command ([0175](docs/decisions/0175-going-back-a-release.md)), and replicas across servers, a busy production spreading over the team's servers ([0178](docs/decisions/0178-a-busy-production-spreads-across-servers.md)) and a failed server's apps starting on the others ([0177](docs/decisions/0177-a-failed-servers-apps-start-elsewhere.md)), built; the runbooks for [going back](docs/guide.md#going-back) and for [incidents](docs/self-hosting.md#when-something-goes-wrong) written; the pentest and GA to come |

## Left to do

A line with a number links the issue that says what it takes, and when it is done.

- **Build servers and GitHub Actions runners that exist only while there is work**, made in the team's own cloud
  account for a job and taken away after it ([#131](https://github.com/Weftsh/weft/issues/131)).
- **More from referrals**: an affiliate flow, and a "Deployed with weft.sh" badge an app may show ([#132](https://github.com/Weftsh/weft/issues/132)).
- **The Marketplace**: databases and other services set up on the team's own servers in one click. Its page lists them
  as coming soon today ([#133](https://github.com/Weftsh/weft/issues/133)).
- **A server that looks after itself**: it says when its disk is filling, and shuts out whoever guesses its SSH
  passwords ([#135](https://github.com/Weftsh/weft/issues/135)).
- **Weft on Weft**: weft.sh and app.weft.sh run on Weft themselves, with a way to recover them, written down and tried,
  that does not need Weft to be up ([#139](https://github.com/Weftsh/weft/issues/139)).
- **Backups and moving**: back up the control plane and restore it, and take a team's configuration from one Weft to
  another ([#140](https://github.com/Weftsh/weft/issues/140)).
- **The pentest**: the [threat model](docs/threat-model.md), which is written, reviewed by the maintainer, then a
  penetration test by somebody outside ([#141](https://github.com/Weftsh/weft/issues/141)).
- **Contracts against the real vendors**: a run started by hand holds OpenSSH's own server to its port's contract. The
  ones for the bucket, the clouds, DNS, PostHog and Stripe are written and wait for the maintainer's keys; GitHub's is
  not written ([#143](https://github.com/Weftsh/weft/issues/143), [0125](docs/decisions/0125-real-vendors.md)).
- **gVisor**: apps and builds can run under it (`WEFT_RUNTIME=gvisor`, [0107](docs/decisions/0107-apps-under-gvisor.md)),
  but an idle app is stopped there, not snapshotted, and so wakes more slowly; and an app from a Dockerfile does not run
  under it ([#145](https://github.com/Weftsh/weft/issues/145)).
- **A rate of their own for each visitor of weft.sh's free tools**, who all share one today ([#306](https://github.com/Weftsh/weft/issues/306)).
- **Run against the real services**: GitHub sign-in, the GitHub App, Vercel's API and Web Risk have run against
  stand-ins, and ACME against Let's Encrypt's test authority; whether each has since run against the real service on
  the hosted Weft is not recorded here.
