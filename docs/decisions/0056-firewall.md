# 0056: Each project's firewall: addresses blocked or let in alone, and a rate limit per address, at the router

Date: 2026-12-03. Status: accepted.

## Question

The PRD's feature table promises "Firewall and bot protection: rate limits and IP rules in the router; managed
rulesets later", v1 basic. What rules, set where, applied to which requests, keyed on which address, and answered
how? The router may sit behind a proxy (Cloudflare's, a load balancer), so whose address is the visitor's?

## Decision

- **Each project has a firewall**, kept with the project like its access policy (decision 0019) and its freeze
  settings (decision 0051), and handed to every router in the routing table, on each of the project's routes:
  production, previews and custom domains alike, since an address worth refusing is refused everywhere.
- **IP rules**: a list of addresses or CIDR ranges (`203.0.113.7`, `198.51.100.0/24`, `2001:db8::/32`), each
  either **blocked** or **allowed**. A blocked address is refused. When any address is allowed, every address that
  no allow rule covers is refused too: "only the office" is one rule. A block wins over an allow. At most 100 rules
  a project; a rule's range is written as its network (`198.51.100.7/24` is kept as `198.51.100.0/24`, said so).
- **A rate limit per address**: `requests` at once, refilled at one each `per_seconds / requests`, so an address
  averages at most `requests` a `per_seconds` and never sends more than `requests` at once (a token bucket, kept
  as GCRA's one timestamp an address). A burst then the refill can let up to twice `requests`, less one, through
  in one window; that is the price of letting a page's twenty assets load at once. An IPv6 visitor counts by its /64, which
  is what one host is usually given. Off by default; `requests` from 1 to a million, `per_seconds` from 1 to a day.
  The limit is each router's: an app served by two servers lets an address through up to twice as often.
- **Answered before anything else**: before the preview's sign-in, the build's routes, a file, an image or a
  wake, so a refused address costs the server nothing and never wakes a frozen app. A refused address gets `403`
  with "This site does not take requests from your address."; one over the limit gets `429` with `Retry-After`
  in whole seconds. Both are counted in the app's metrics as 4xx (decision 0054). Weft's uptime check (decision
  0055) meets the same firewall, and any answer under 500 counts as up, so a firewall never makes production read
  as down.
  Changed 21 December 2026: a WebSocket is the one switch of protocol the router makes, so nothing reaches an app in a
  tunnel past these rules.
- **The visitor's address is the connection's**, never a header a visitor can write. A server whose router sits
  behind a proxy says so with `WEFT_TRUSTED_PROXIES` (CIDR ranges, comma-separated): from a peer in one of them,
  the visitor is the rightmost `X-Forwarded-For` address that is not itself a trusted proxy. The router then
  forwards that address to the app as `X-Forwarded-For`, replacing whatever the visitor sent. An IPv4 visitor
  seen on a dual-stack socket (`::ffff:203.0.113.7`) is read as IPv4.
  Changed 21 December 2026: the app is told it as `X-Real-IP` and `X-Vercel-Forwarded-For` too, which reached it as the
  visitor wrote them, and is sent no other header an address is read from (decision DRAFT-what-an-app-is-told-of-a-request).
- **The server's own requests pass**: the agent's crons go through the router (decision 0021) carrying a key
  the agent writes beside the builds, where no app can read it, and the router lets a request from the server
  itself with that key past the firewall, and past sign-in where production asks for it (decision 0059's access
  log counts it as "this server's own request"), then takes the key off before the app sees the request. A
  project that lets in its office alone, or protects production, still has its crons and background jobs run. The key is 32 random bytes, made by the agent the first
  time a cron runs and readable by its user alone (the router runs as the same user), and it counts only from a
  loopback connection: leaked, it opens nothing from elsewhere. A request whose connection's address the router
  does not know (none in production) is refused by any project with rules.
- **A rule a router cannot read refuses everyone** for that project, rather than guess: an older router handed
  a newer control plane's rule would otherwise let in the address the rule was there to stop.
- **Set with five operations** in the contract (`firewall.get`, `firewall.block`, `firewall.allow`,
  `firewall.remove`, `firewall.limit`), so the CLI (`weft firewall ...`), MCP and the dashboard's Access tab all
  have them. Changing the firewall is guarded as production is (`Guard::Production`): it decides who reaches it.
  Each change is in the activity log, by whoever made it. The project store makes each change to the
  firewall it holds in one step (under the project's row lock in Postgres), so two people changing it at once
  both have their way, and the hundred-rule limit holds.

## Why

The router is the one place every request passes, on the customer's own server, and it already decides access
there with no call to the control plane (decision 0019), so the firewall works while the control plane is down.
Block and allow lists, with a block winning, are what Vercel's IP blocking and every web server's allow/deny
offer, and cover the two asks people make: keep someone out, and keep everyone but us out. A per-address limit
with a burst is what stops one client hammering a login form without throttling a page that loads twenty assets
at once. GCRA keeps one timestamp per address, so the router's memory grows with the number of addresses seen
within one window, not with requests; entries whose time has passed are dropped as it goes. A router counts at
most 100,000 addresses at once: past that it forgets the half nearest their due time, which hands each of them
back no more than its burst, so a flood from many addresses cannot run a small server out of memory.

Trusting `X-Forwarded-For` by default would let anyone pick their own address and walk round every rule, so it is
trusted only from proxies the operator names.

No TLA+ model: what two processes do at once here is one step each. Two changes to one project's firewall are
each one transaction under the project's row lock; a router's limiter is one map behind one lock; and a change
of rules reaches routers as the routing table does, as freeze settings do, the newest table winning.

## Where this differs from the PRD

None: this is the PRD's "rate limits and IP rules in the router", v1 basic. Managed rulesets (bot signatures,
OWASP rules), challenges, rules by path, country or header, and a limit shared across servers are later.

## What this leaves for later

- Rules on a path, method, header or country, and actions other than refuse (challenge, log only).
- A rate limit shared between a project's servers.
- Managed rulesets.
