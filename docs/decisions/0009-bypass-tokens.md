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
- One header is what CI systems and agents already know how to send.

## What this leaves for later

- GitHub sign-in for people, with the access policy (`weft_domain::access`) the router then evaluates.
- Production protection, which a `previews-and-production` token will open; today production is public.
- Expiring share links.

## Changed 21 December 2026: a browser is given the cookie, never the header

This decision named Playwright's `extraHTTPHeaders` as a way to send the token, and the agent skill told agents to
use it. A browser context sends those headers with every request its pages make, whichever host they go to, so a
preview that loads a font or an analytics script handed that host a token that opens every preview of the project
until it is revoked: the leak a token in a URL was refused for. The header is for a request made to the preview
itself. A browser gets the cookie, which goes back to that one host alone, from one such request
(`context.request.get` with both headers, which shares its cookies with the context's pages). `cargo xtask check`
refuses advice to do otherwise in the skill, the guides and what the web packages say.

## Changed 21 December 2026: a project may have a hundred

Nothing counted them, and each token's digest is in the routing table of every server of its team, whose size decides
whether a change to any of the team's projects reaches them.

- A project has 100 at most (`MAX_BYPASS_TOKENS`), counted and written in one step. One more is refused, saying how to
  list and revoke them. A project that has more already keeps them all, and can make none until it is under.
- An agent token that reaches previews may revoke a token that opens previews alone, as it may make one: a script that
  makes one for each run can clear up after itself. One that opens production is production's to revoke, as before.
- An access policy names 200 at most (0019) and a project has 750 share links at most (0186), as both are in the same
  table. One more of any of the three is refused as a conflict with what is there. `weft_contracts::routing_limits`
  holds a team of fifty projects at every one of these, with a hundred routes each, under 8 MB, where every agent reads
  10, and does not compile when the table gains a field nobody has bounded.
- Routes are not capped yet. A project has one for each branch that was ever built, a deleted branch's too until its
  project goes, and one for each custom domain. Each is 200 to 400 bytes, so tens of thousands of them in one team pass
  what an agent reads, and no change reaches that team's servers from then on. Until a deleted branch's preview is
  removed (0007 leaves that for later), what holds this is that the control plane logs an error naming a team whose
  table passes 8 MB, for its operator to look.
