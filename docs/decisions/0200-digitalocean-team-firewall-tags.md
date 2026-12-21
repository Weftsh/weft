# 0200: DigitalOcean per-team firewall tags

Date: 2026-12-21. Status: accepted. Closes the open follow-up in decision 0038 ("tags that name the installation") for DigitalOcean trusted sources (WEF-93).

## Question

When Weft scales DigitalOcean droplets up and down, how does a team keep Managed Postgres, Redis/Valkey or Cloud Firewall access working without re-editing droplet ids in each trusted-sources list?

## Decision

- **Keep the platform tag `weft`.** Create, list, settle and connect still discover Weft's droplets by that tag alone (decisions 0021, 0038). Existing droplets that carry only `weft` keep working.
- **Add a second tag on every create:** `weft-team-<slug>`, derived from the team's id, sanitized to DigitalOcean's tag alphabet (lowercase letters, digits, `:`, `-`, `_`, at most 255 characters). The create payload is `"tags": ["weft", "weft-team-<slug>"]`.
- **Hetzner and Vultr ignore the extra tag** for now: only DigitalOcean's Managed DB and Cloud Firewall product uses tags this way. The port still carries `extra_tags` so another provider can attach them later.
- **Expose the tags on `CloudView`:** `firewall_tags` is present only when the account is DigitalOcean, listing `weft` and the team's tag. The dashboard's Servers page shows them with Copy buttons and one line of copy; the guide names them under "Servers in your own cloud account".

## Consequences

- A team adds `weft-team-<slug>` (and optionally `weft`) once to each Managed DB or Cloud Firewall trusted source; Weft's autoscaler can replace droplets without further edits.
- Orphan discovery across installations (0038's remaining follow-up) is not solved by this: list still filters on `weft` alone so another Weft sharing the account is left alone.
