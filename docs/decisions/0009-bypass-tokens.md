# 0009: Bypass tokens open previews before GitHub sign-in exists

Date: 2026-12-02. Status: accepted.

## Question

Previews are zero-trust: the router refuses anyone it has not identified, and until GitHub sign-in lands
that is everyone. The PRD's agent loop ("runs Playwright against the preview with a bypass token") and CI
need a way in that does not weaken that.

## Decision

`weft bypass create <project>` makes a token: 256 bits from the OS, shown once. The control plane keeps
only its SHA-256 digest and sends the digests of every project's tokens to the routers in the routing
table. A preview opens for a request whose `x-weft-protection-bypass` header carries a token of that
preview's own project (as Vercel's `x-vercel-protection-bypass`); with `x-weft-set-bypass-cookie: true`
the router also sets an `HttpOnly`, `Secure`, `SameSite=Lax` cookie for browsers. A token in the URL is
refused, since URLs end up in logs and referrers. A revoked token stops working at each router's next
refresh. Making a token is the project's opt-in, which the PRD defaults to off.

## Why

- A copy of the database, or of a server's `routes.json`, holds digests only: a digest is not a token.
- One header is what CI systems, Playwright (`extraHTTPHeaders`) and agents already know how to send.

## What this leaves for later

- GitHub sign-in for people, with the access policy (`weft_domain::access`) the router then evaluates.
- Production protection, which a `previews-and-production` token will open; today production is public.
- Expiring share links.
