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
  write-only project variables for production and/or preview, so apps never copy secrets by hand.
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
