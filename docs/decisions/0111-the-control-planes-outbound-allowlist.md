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

## Changed 21 December 2026: what counts as public

`weft_domain::is_public` was a list of `if`s that knew only some of the ranges kept for something else, and not the
forms in which an IPv6 address carries an IPv4 one.

- **It is a table now** (`crates/domain/src/address.rs`), of IANA's special-purpose registries for IPv4 and IPv6, and
  an address that carries an IPv4 one is judged by that one too. A property test tries every range's ends and every
  way to carry a private address.
- **A crate that opens a connection says who names the host.** `cargo xtask check` (`xtask/src/security/outbound.rs`)
  holds a list of every adapter with a client of its own: one whose host comes from a customer must judge each address
  as it resolves and connect to the one it judged, and an adapter that is on no list fails until it is put on one. That
  it has a client is read from its Cargo.toml (ureq, hyper-util, russh, lettre, instant-acme, sqlx, tokio's `net`), and
  a socket opened with tokio or the standard library alone from its code.
- **What was saved is still read.** The table narrows what is taken from now on, so a webhook's URL is read back by its
  form alone (`WebhookUrl::saved`): one at an address now refused fails its own deliveries, is still its team's to see
  and to remove, and never stops another's (decision 0209).
- **What this cannot know**: a network's own NAT64 prefix, chosen by its operator, looks like any other public IPv6
  range. An operator with one blocks private destinations at the NAT64 itself.

## Changed 21 December 2026: how much, and for how long

A review found that where the control plane may reach was held, and how much came back, and for how long, was not
everywhere. Buckets, servers, git hosts and certificate authorities are other people's machines: what one of them sends,
or never sends, is not for the control plane, or another team, to pay for.

- **Every answer is read up to a most.** `weft_ports::read_at_most`, `text_at_most`, `copy_at_most` and, for what is
  shown as it comes (`weft logs --whole`), `at_most` are the way through: 10 MB for a vendor's JSON or XML, 64 KB for
  one read only to say what went wrong, 64 MB for an object held whole, 5 GB for one written to a file, 1 MB for what
  a command prints over SSH. Past it the call fails and says so. The router's and the ACME client's, over hyper, are
  `Limited` the same way.
- **Every call has a deadline**, set where its client is made. The S3 client gives each call its own: 30 s, and longer
  by the size of what it moves at 32 KB a second, the slowest link worth waiting on, up to 30 minutes (a server at the
  end of a home's uplink keeps its caches in the bucket too), and 30 s for a whole listing. SSH's sign-in is inside
  its connect limit, and git and all it started are killed as one group 20 minutes in.
- **Every listing has a last page**: 100 for a bucket, 1,000 for a DNS provider's records, 50 for a cloud's.
- **A team holds at most 8 of the control plane's threads with its bucket, and all teams 256 of tokio's 512**
  (`bins/control-plane/src/team_turns.rs`). A deadline alone was not enough: requests that each wait 30 s add up faster
  than they end. A call that finds none for 30 s says whose it waited for: its own team's, or everybody's, when the
  control plane is busy with other teams' buckets, which its log says once each time they run out.
- **Held by rules**: Semgrep's `body-read-without-a-most`, and ast-grep's `http-client-without-a-deadline` and
  `listing-with-no-last-page`.
- **And by tests.** `weft_testkit::endless::Endless` is a vendor whose answer never ends: the bucket's client, the
  certificate authority's, the one the three clouds share, Cloudflare's, DigitalOcean's domains', Route 53's,
  GitHub's, Stripe's, Vercel's and Web Risk's each meet it and take no more than their most. The bucket's, the clouds'
  and the three DNS providers' listings each meet one that always names another page. Git meets a host that never
  answers and a commit message of megabytes, and SSH a server that never finishes the sign-in and a command that
  prints for ever. PostHog's answers are read no further than their status and the mail relay's by its client alone,
  and no test sends either one without end; nor does one try the 512 MB a toolchain may be, which `read_at_most` holds
  like the rest.
