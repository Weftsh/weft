# 0214: Marketplace foundation and Self-Hosted Neon

Date: 2026-12-21. Status: accepted.

## Question

How does Weft offer curated self-hosted services (databases, auth, caches, …) on a team's own servers, with
automatic env wiring into projects and BYO-S3 backup/restore for stateful ones, without turning Weft into a
managed SaaS for those services?

## Decision

- **A declarative catalog** in the domain (`weft_domain::marketplace`) lists every curated template: metadata,
  category, container/runtime spec, health check, required config, exported env vars, backup capability flags,
  and `available` vs `coming_soon`. Follow-on PRs add templates as catalog entries; they do not change the
  marketplace contract.
- **Instances are team-owned**, named like networks, capped at 50 per team. Provisioning creates a sealed
  password, places the service (agent starts the image), and tracks status (`provisioning` → `running`, plus
  `backing_up` / `restoring` / `failed` / `stopped`).
- **Linking a project** injects the template's exported env vars (for Self-Hosted Neon: `DATABASE_URL`) as
  project variables, so apps never copy secrets by hand (changed below: where, and in place of what).
- **BYO-S3 backup & one-click restore** is a first-class contract for stateful templates: the team configures
  its own S3-compatible bucket credentials (sealed at rest, never logged), triggers on-demand (and optionally
  scheduled) backups, and restores from a completed backup object in that bucket.
- **Self-Hosted Neon** is the first curated database template (Postgres 16, full backup contract, recommended):
  **Phase 1** (this decision) ships it as **Coming Soon** with the marketplace catalog, Postgres schema,
  API/CLI/MCP/SDK/dashboard, and BYO-S3 backup **config** contracts. **Phase 2** wires agent container
  reconciliation and live BYO-S3 `pg_dump`/`pg_restore`, then flips Neon to Available. Other roadmap slots
  (Coming Soon) cover Logto/Authentik, Valkey, Garage/SeaweedFS, Lago, **Svix** (recommended for webhooks),
  Umami/Plausible CE, GlitchTip/Uptime Kuma, Meilisearch/Typesense, n8n/Inngest/Trigger.dev,
  Soketi/Listmonk/Gotenberg, and self-hosted GitHub Actions runners.
- **Surfaces**: `marketplace.*` operations on the API, CLI, and MCP; a Marketplace page in the dashboard.
- Weft remains **open-code / source-available (`FSL-1.1-ALv2`)**.

## Consequences

- Migration `0089_marketplace` holds instances, links, backup config, and backup records.
- Agents reconcile Available templates (start/stop image, run backup/restore) once Phase 2 lands. Coming Soon
  entries are browseable only until their follow-on PR lands runtime support; Neon stays Coming Soon here so
  the foundation never ships a half-wired Available feature.

## Changed 21 December 2026: what a link writes, and what it leaves alone

A review of the foundation, before anything can be provisioned, found that a link wrote over a variable of the same
name without a word, that an unlink or a delete took `DATABASE_URL` away whoever had set it since, that both
environments were the default, and that nothing the project runs took the change.

- **A link never takes a variable's place.** It is refused, with what to do instead, where the project already has the
  name in an environment it would write: set by hand, or by another service's link. A project variable keeps the
  service that wrote it (`env_vars.service`), and an unlink or a delete takes away exactly those; a
  value set by hand since is the team's own and stays.
- **Production alone, unless someone says otherwise.** Any branch gets a preview, and a preview given the service
  reads and writes the very database production does, as the same user. `--environment both` says it is meant.
- **The links, the variables and the service change together**, in one transaction that holds the project against its
  deletion. Letting go of a service never opens its password: one that no longer opens could not be unlinked, and its
  delete left the variables for good.
- **What runs takes the change**, as with any variable (decision 0109): link, unlink and delete deploy again the
  environments they changed, say which, and take `--dry-run` and `--no-redeploy`. A link is `PUT .../links/{project}`,
  so the activity log names the project.
- They are project variables like any other, not write-only ones: `env pull` and `env export` give them out to whoever
  may read production's.
