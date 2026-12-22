---
name: migrate-from-vercel
description: Move a Vercel project to Weft — import repository settings and env where available, check vercel.json compatibility, cut DNS over with zero downtime, and verify TLS after the name flips.
---

# Migrate from Vercel to Weft

## Steps

1. Run the keyless `vercel_json` / compatibility check on the project's `vercel.json` (or paste via the keyless tools). Mention every key Weft does not apply.
2. Estimate cost with `vercel_savings` so the person sees the monthly difference.
3. Create the Weft project (`create_project`) pointing at the same GitHub repo, or `import` from Vercel when the team has a Vercel token.
4. Copy environment variables with `set_env` — use URL elicitation for secrets so values never pass through chat.
5. Deploy a preview branch first; verify with a bypass token.
6. Point the custom domain at Weft (see domain-check skill / `domain_check` tool). Weft waits for DNS before ACME so Coolify/Vercel cutovers do not burn rate limits.
7. Promote production once the preview is good; leave the old host until TLS is active on Weft.

## Notes

- Weft is open-code / source-available under FSL-1.1-ALv2 (not an OSI-approved license).
- Framework presets cover Next.js, Astro, SvelteKit, Nuxt, Remix, Vite, and more.
