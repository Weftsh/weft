# Roadmap

Where Weft Deploy stands against its plan, phase by phase, and what is left. It changes as the work does; what has
shipped is in the [changelog](CHANGELOG.md). How it is kept: [decision 0110](docs/decisions/0110-changelog-roadmap-cla-openapi.md).

## Phases

Each phase ends at a gate: the thing that must be true before the next one starts.

| Phase | What it holds | Gate | Where it stands |
| --- | --- | --- | --- |
| 0. Spikes | Checkpoint and restore on small servers, SSH install and an outbound agent, functions, the lifecycle and agent-update models | Wake under 2 s at p95, or a spin-down fallback chosen | Built: snapshots with CRIU where the server allows them, a fresh start where not ([0052](docs/decisions/0052-snapshots-of-frozen-apps.md)) |
| 1. Core deploy | Control plane, SSH install, agent, router, domains, TLS, the contract, CLI, GitHub App, builds on customer servers | A server connected to a live URL in under 5 minutes | Built; run end to end by hand ([e2e](docs/e2e.md)) |
| 2. Previews and lifecycle | Protected previews, freeze and wake, rollback, logs, the dashboard, MCP, the agent skill, bring-your-own S3 | Every v1 scenario green | Built; every scenario in `specs/features` passes in CI |
| 3. Hosted beta | Per-server billing, managed DNS, signed staged agent updates, autoscaling on DigitalOcean, Hetzner and Vultr, self-hosting | 30 days on staging with chaos runs passing | Built; 0.1.0 is released and the hosted Weft is live at [app.weft.sh](https://app.weft.sh) |
| 4. GA | External pentest, upgrade tests from two releases back, docs and llms.txt, replicas across servers, launch | Launch | Docs and llms.txt, the upgrade test from two releases back, going back a release in one command ([0175](docs/decisions/0175-going-back-a-release.md)), and replicas across servers, a busy production spreading over the team's servers ([0178](docs/decisions/0178-a-busy-production-spreads-across-servers.md)), built; the pentest and GA to come |

## Left to do

- **gVisor** as an option for apps and builds (`WEFT_RUNTIME=gvisor`, [0107](docs/decisions/0107-apps-under-gvisor.md)): built,
  each app in a network of its own as under runc ([0166](docs/decisions/0166-every-app-has-a-network-of-its-own.md)),
  and tested on CI with gVisor's own runsc (Ubuntu 26.04's package crashes). Left: an idle app under gVisor is stopped
  rather than snapshotted, and an app from a Dockerfile runs only under runc.
- **Real-vendor contracts**: each port's contract against the real vendor runs on demand, and OpenSSH's needs nothing;
  the bucket, cloud, DNS, Stripe and GitHub ones wait on the maintainer's secrets.
- **For GA**: the threat model ([written](docs/threat-model.md), waiting for review) and an external pentest.
  Replicas across servers are built: a busy production spreads over the team's servers, its routers sending on to
  each other over the channel between them, encrypted and each end proven by its key
  ([0178](docs/decisions/0178-a-busy-production-spreads-across-servers.md)), and a failed server's apps start on the
  team's other servers ([0177](docs/decisions/0177-a-failed-servers-apps-start-elsewhere.md)). The runbooks for going back and
  for incidents are written ([the guide](docs/guide.md#going-back),
  [self-hosting](docs/self-hosting.md#when-something-goes-wrong)) and were walked through by hand (`docs/e2e.md`, 164).
- **Run against the real services**: GitHub sign-in and the GitHub App, a real cloud, Vercel's API, ACME, Stripe and
  Web Risk have run against stand-ins; whether each has since run against the real service on the hosted Weft is not recorded here.
- **The first release**, [0.1.0](https://github.com/Weftsh/weft/releases/tag/v0.1.0), is out (19 December 2026).
