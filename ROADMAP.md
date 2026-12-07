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
| 3. Hosted beta | Per-server billing, managed DNS, signed staged agent updates, autoscaling on DigitalOcean, Hetzner and Vultr, self-hosting | 30 days on staging with chaos runs passing | Built; staging and its 30 days are next |
| 4. GA | External pentest, upgrade tests from two releases back, docs and llms.txt, replicas across servers, launch | Launch | Docs and llms.txt built; the rest to come |

## Left to do

- **gVisor** as an option for apps and builds: built, and held back until CI has gVisor's own runsc, as Ubuntu
  26.04's own package crashes.
- **Snapshots on installed servers.** Idle apps freeze with CRIU where the agent runs as root; servers Weft installs
  run it as a service user, so their apps wake from a fresh start until a root helper does the checkpoint.
- **An outbound allowlist for the control plane**: the hosts each configured service needs, enforced in its HTTP
  clients.
- **The heavy suites**: real-vendor contracts, the VM matrix, load, fuzzing, chaos and upgrade tests, on demand;
  coverage and a migration lint in CI.
- **For GA**: replicas of one app across servers with load balancing between them, upgrade tests from two releases
  back, and an external pentest.
- **Run against the real services**: GitHub sign-in and the GitHub App, a real cloud, Vercel's API, ACME, Stripe and
  Web Risk have run against stand-ins; staging runs them for real.
- **The first release**, 0.1.0, once staging has run.
