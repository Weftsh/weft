---
name: migrate-from-coolify
description: Cut over from Coolify to Weft with zero-downtime DNS — deploy on Weft first, flip DNS when ready, and let Weft wait for the name before ACME so failed validations do not burn Let's Encrypt quota.
---

# Migrate from Coolify to Weft

## Steps

1. Create the Weft project and deploy the same commit as a preview while Coolify still serves production.
2. Add the custom domain on Weft. Do not point DNS yet — Weft parks issuance until the name resolves to this server or edge address.
3. When ready, flip the DNS A/AAAA (or CNAME) from Coolify to Weft. Weft retries DNS every 20s and fires ACME as soon as the name flips.
4. Confirm `servers.diagnose` / domain status shows TLS active.
5. Retire the Coolify app after production is healthy on Weft.

## Notes

- Use `domain_check` for CAA and record advice before the flip.
- Keep Coolify up until HTTPS works on Weft so visitors are never refused.
