# 0050: Free subdomains point at the servers that serve them

Date: 2026-12-03. Status: accepted; being built.

## Question

The PRD: "Each app gets a free subdomain on our platform domain; previews live on a separate previews domain
on the Public Suffix List. We manage that DNS and point records at the customer's server." Self-hosters "get
DNS from their control plane or through a Dns adapter for their DNS provider (Cloudflare and Route 53 first)".
Apps had their names (`<project>.<platform domain>`, `<branch>--<project>.<previews domain>`) and the router
answered them, but nothing pointed those names at a server: a visitor's browser found nothing. What does the
control plane need to know, and how does it keep the records true?

## Decision

- **A server says where it is reached.** Each agent call carries its server's public address: the one the
  operator set (`WEFT_PUBLIC_ADDRESS`, for a server behind NAT), or else the local address of the agent's
  route to the control plane, which on a server with its public address on its own interface (DigitalOcean,
  Hetzner, Vultr and most others) is that address. It cannot be known when a cloud server's install runs (its
  address is given after), so the agent finds it each time it starts. The control plane keeps the last one,
  and `weft servers list` and the API show it.
- **The zone is derived, never edited.** The names to publish are those the routing table sends somewhere
  (production and each preview, on the platform and previews domains; never a custom domain, whose DNS is its
  owner's), each pointing at the addresses of the servers that route it. A private or local address is left
  out unless the operator allows it (`WEFT_DNS_PRIVATE_ADDRESSES`), so our domain never points into someone's
  network.
- **A `Dns` port publishes it**, behind which sit the control plane answering DNS for its own domains (for a
  self-hoster who delegates the domains to it), and providers' APIs (Cloudflare first, then Route 53). A loop
  on every control plane reconciles the published zone to the derived one, as the autoscaler's does: what is
  missing is set, what is wrong is replaced, what is not in the zone any more is removed.

## Built so far

- Servers report and keep their address (this commit). The zone, the port, the loop and the adapters follow,
  each in its own commit, and this file says when each lands.

## What this leaves for later

- Wildcard certificates for previews by DNS-01, answered through the same port (decision 0018).
- Pulling a failing server's records within seconds (the PRD's Phase 4), and edge mode's floating IP.
