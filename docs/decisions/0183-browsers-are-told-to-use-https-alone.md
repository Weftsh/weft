# 0183: Browsers are told to come back over HTTPS alone

Date: 2026-12-11. Status: accepted. Adds to decisions 0018 (HTTPS at the router), 0060 (the self-hosted control
plane, put behind HTTPS by its operator) and 0120 (the headers every control plane answer carries).

## Question

The router sends plain HTTP to HTTPS once a host has a certificate (decision 0018), and the dashboard's cookies are
`Secure` and `__Host-` over HTTPS (decision 0173). But nothing told a browser to stay on HTTPS: someone on a visitor's
path (a café's network, say) could answer the next `http://` request themselves before the redirect, and keep the
visitor on plain HTTP from then on (the threat model's gap 21: "No HSTS header was found in the router or control
plane code"). Vercel tells browsers `Strict-Transport-Security: max-age=63072000` of every custom domain, and lets a
project's own headers change it. What should Weft's routers and control plane say, and when?

## Decision

- **The router tells the browser on every answer it gives a visitor over TLS**: `Strict-Transport-Security:
  max-age=63072000`, two years, as Vercel does (`TRANSPORT_SECURITY` in `bins/router/src/https.rs`). It is added where
  the HTTPS listener hands each visitor's answer back, so it is on every answer for every name the router has a
  certificate for: an app's, a preview's under the previews wildcard, a refusal, a waking page, a sign-in page.
- **Not of the names below**: no `includeSubDomains`. A custom domain's other names may be served somewhere that has
  no HTTPS, and a browser holding the domain's whole tree to HTTPS would break them. No `preload` either: the preload
  list is a choice for whoever owns the domain.
- **A deploy or an app that sets its own keeps its own**: a `Strict-Transport-Security` header from `vercel.json`'s
  `headers`, a build output's routes or the app's answer is left as it is, with no second one beside it, as on
  Vercel. That is how a project adds `includeSubDomains; preload`, or `max-age=0` to have browsers forget it.
- **Never over plain HTTP**: a browser ignores the header there (a man in the middle could say anything), and the
  router sends none, so a host with no certificate yet tells browsers nothing that would lock them out of it.
- **Answers a router sends on for another** (a move's old server, an edge server, a spread production's servers) are
  told it by the router that has the visitor's TLS connection, as every other answer it hands back is. The channel
  between routers adds nothing of its own.
- **The control plane tells the browser on every answer where browsers reach it over HTTPS**, read from
  `WEFT_PUBLIC_URL` (`TRANSPORT_SECURITY` in `bins/control-plane/src/http/page_policy.rs`, with `nosniff` and the page
  policy of decision 0120): the dashboard, the API, the sign-in pages. A control plane reached over plain HTTP sends
  none: it is the operator's to put behind HTTPS (decision 0060), and until then it has nothing to hold browsers to.

## What this leaves

A visitor's first request to a name, before any answer over HTTPS reached their browser, can still be kept on plain
HTTP by someone on the path: only the browsers' preload list closes that, and it is the domain owner's to join (with
`includeSubDomains; preload` in the project's own headers). A browser that was told keeps to HTTPS for two years, so a
domain moved off Weft to a host with no HTTPS stays unreachable in it until then, as a domain moved off Vercel does.

## Added 24 December 2026: where our own Caddy is in front, it alone says so

app.weft.sh and mcp.weft.sh sent the header twice, and weft.sh's tools too: the control plane's, and Caddy's (#274).
Caddy says it there, and `X-Content-Type-Options` with it, as its own answers (mcp.weft.sh's 404, a 502 while the
control plane is away) need them as well; it takes the control plane's out of what it passes on (`said_once` in
`.github/deploy/Caddyfile`). The control plane says both as before, for whoever runs one behind a proxy of their own.
weft.sh's pages also send a `Referrer-Policy`, and a policy that lets no site frame them and no form post elsewhere.
`verify-live.sh` asks the three names for each after a deploy, and puts back one that lost any.
