# 0111: What the control plane reaches out to

Date: 2026-12-07. Status: accepted.

## Question

The PRD's "Repo design rules" ask for "outbound allowlists for the control plane". The control plane holds every
team's credentials (cloud tokens, bucket keys, GitHub installation tokens) and the operator's own (Stripe, Web Risk,
Cloudflare or Route 53, SMTP). Which hosts may it reach, how is that held in code rather than by convention, and how
does an operator who wants a wall of their own know what to let through?

## Decision

- **Each vendor's client reaches its own host and nothing else.** A client is made with the address its setting
  names (GitHub's web and API, Stripe, Web Risk, PostHog, Cloudflare, Route 53, DigitalOcean, Hetzner, Vultr,
  Vercel) and builds every request from that address and a path; none takes a URL from an answer. And none follows
  a redirect (`max_redirects(0)` on every one of them, and on the S3 client): ureq follows ten by default, keeping
  every header but `Authorization`, so a redirect from any of them, or from whatever answers in its place, would
  have handed Web Risk's key (`x-goog-api-key`) or a Route 53 session token (`x-amz-security-token`) to another
  host, and taken the others' requests there with what they carry. A vendor's 3xx is now an answer like any other
  failure. GitHub answers a renamed repository's API calls with a 301: that is now reported as a failure, where it
  was followed with the token dropped.
- **Addresses a team names are reached only where they are public.** Its bucket's endpoint (decision 0046,
  `WEFT_STORAGE_PRIVATE_ENDPOINTS=1` for a control plane on the operator's own network), its servers over SSH
  (`WEFT_SSH_PRIVATE_ADDRESSES=1` likewise) and its productions' addresses, checked for uptime and certificates
  (decisions 0055 and 0098), are judged address by address as each name resolves, the address judged being the one
  connected to, and nothing is sent through a proxy that would be judged in their place. Before this decision, a
  server's address was not held so: `weft servers connect 10.0.0.5` then `install` had the control plane open a
  connection on its own network, and say whether something answered there.
- **The control plane says what it reaches.** As it starts it logs each host its settings make it reach, as
  `host:port` with what for (the database, GitHub, the clouds, Vercel, where names are published, the mail relay,
  Stripe, Web Risk, PostHog, the resolver custom domains are looked up with), so an operator can let exactly those
  through, and which addresses teams name it reaches at public addresses only. A URL's user and password are never
  said: everything before its last `@` is left out.
- **Each vendor client has a test that tries it.** `weft_testkit::redirect::Redirecting` is a vendor whose every
  answer is a 302 (which a client follows for any method) to a second address that records what reached it. Each
  client is pointed at it and must send nothing there: before this decision, each of them did.

## Where it stands

Built. The vendor clients' tests fail without `max_redirects(0)`, and the SSH adapter's without its rule. As it starts,
the control plane logs every host its settings make it reach, `host:port` and what for, with no URL's user or password
(`bins/control-plane/src/egress.rs`), and which of the addresses teams name it reaches at private addresses too;
`docs/self-hosting.md` sets the same out as a table for an operator's firewall.
