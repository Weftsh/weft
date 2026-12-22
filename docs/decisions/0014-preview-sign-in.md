# 0014: Previews behind GitHub sign-in, checked by the router alone

Date: 2026-12-02. Status: accepted.

## Question

The PRD protects every preview at the router, "before it reaches or wakes the app", with GitHub sign-in at a
central auth domain, and asks that previews stay protected and fast when the control plane is unreachable.
Until now a preview opened only for a bypass token (0009). How does a person get from a preview URL to the
preview, and what does the router check on each request without calling out?

## Decision

- **The router sends a person to sign in.** A browser (a `GET` or `HEAD`) without a valid session for a
  preview host is redirected to the control plane's `/v1/auth/preview` with the host, the path it asked for
  and a challenge: the SHA-256 digest of a random verifier the router keeps in a `weft_pending` cookie on that
  host. Anything else gets a 401 that says how to sign in or send a bypass token.
- **The control plane decides, and signs.** It signs the person in with GitHub if they are not (0013),
  checks the host is a preview of one of the team's projects, and applies the project's access policy (team
  members by default, `weft_domain::decide`). If allowed, it signs a grant with Ed25519: the host, the
  project, the login with the organisations and teams GitHub listed, when it was issued, when it runs out
  (12 hours, or the end of the control-plane session if sooner; an hour after GitHub was read since decision
  0072) and the challenge. The browser takes it to
  the preview's `/.weft/auth`. If not, the person is told, and nothing reaches the app.
- **The router keeps it only for the browser that asked.** `/.weft/auth` checks the signature with the
  public key in the routing table, that the grant is for this host and still current, and that the digest
  of the browser's own `weft_pending` verifier is the grant's challenge. Then it sets `weft_preview` (the grant
  and the verifier, `HttpOnly`, `SameSite=Lax`, `Secure` over HTTPS) and sends the browser on to the path. A
  grant that leaks from a URL or a log opens nothing without the verifier, which never left the browser.
- **Every request is decided again, locally.** The router checks the cookie's signature, host, expiry and
  verifier, then the policy against the team's members as of its latest routing table: removing a member
  closes their previews at the router's next refresh (seconds), with no call out. The routing table carries
  the public key, the sign-in address and the members.
- **The app never sees Weft's credentials.** The router removes its cookies (`weft_preview`, `weft_pending`,
  the bypass cookie) from what it passes to the app.
  Changed 21 December 2026: nor do the build's routes and middleware, which anyone who can push a branch writes and
  which could send a credential on in a redirect. They are taken off as soon as the visitor is let in
  (decision 0223).
- **One key.** The signing key is derived from `WEFT_SECRET_KEY`, so grants survive a restart; without one, a
  fresh key lives as long as the control plane's memory, as sealed variables do.

Changed 21 December 2026 (decision 0219): the grant and the routing table's members carry each
GitHub account's number, and the router lets a member in by it, so somebody else who takes a member's login is not let in.

Changed 21 December 2026: the grant says only the organisations and teams the project's policy names
(`weft_contracts::NamedGroups`), and no longer all a person is in: it is read by whoever runs the server the preview is
on. When a policy comes to name an organisation or a team, a browser whose grant it keeps out, and which was signed more
than a minute before, is sent to sign in again, which says whether they are in it; with GitHub's sign-in still open that
asks them nothing. A control plane people reach over HTTPS also sends a grant to an HTTPS origin alone (`HostOrigin`),
but for `localhost` and names under it. The install script's routers say they are on HTTPS (they serve it themselves).
One behind something else that does says so with `WEFT_ROUTER_SCHEME=https`; until it does, the page that refuses leads
whoever asked on over HTTPS.

## Why

- Asymmetric signatures: a router can check a grant but never make one, so one compromised server cannot
  open another team's previews.
- The verifier binding (as OAuth's PKCE) keeps the grant off every URL that matters, with no store on the
  router and no call from the router to the control plane.
- Membership from the routing table is what `specs/tla/AuthSession.tla` already models: revocations reach
  the router over the agent connection, and the router checks each request against what it has received.
  Its `cache` version, which must break, is the router that would trust a member flag inside the grant.

## What this leaves for later

- Per-project policies beyond team members (organisations, teams, named users, share links, production
  protection): the policy type exists in the domain; storing and editing it comes next.
- Passing the identity to the app as a signed header.
- A previews domain of its own on the Public Suffix List, and TLS at the router: until then the router
  speaks the scheme it is told (`WEFT_ROUTER_SCHEME`, `http` by default), and its cookies are `Secure` over
  HTTPS only.
