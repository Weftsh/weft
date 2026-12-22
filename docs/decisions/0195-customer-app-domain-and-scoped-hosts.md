# 0195: Customer apps on a domain of their own, with scoped hosts

Date: 2026-12-20. Status: accepted.

## Question

Customer apps shared the platform domain with weft.sh's marketing site and `app.weft.sh`, and a project's
name alone was its free address (`shop.weft.sh`), unique across every team (decision 0041). Two teams could
not both have `shop`, and BYO or cloud servers still needed someone to publish DNS for that name before HTTPS
worked. How do customer apps get a dedicated default domain, collision-free hosts, and automatic DNS?

## Decision

- **Customer apps never live under `weft.sh`.** The operator sets `WEFT_PLATFORM_DOMAIN` (and
  `WEFT_PREVIEWS_DOMAIN`) to the customer-app zone — on the hosted control plane, `weft.cx` and
  `preview.weft.cx`. `weft.sh` stays the marketing site; `WEFT_PUBLIC_URL` (e.g. `https://app.weft.sh`) stays
  the control plane. Nothing about those hosts is derived from the platform domain.
- **Every project's free host is scoped.** Production is `<project>-<scope>.<platform domain>`; a preview is
  `<branch>--<project>-<scope>.<previews domain>`, still one DNS label. `<scope>` is eight lowercase
  alphanumeric characters derived from the project id (`project_scope`), so two teams naming a project `api`
  get different hosts. The scope is computed, never stored. A label stays ≤ 63 characters: the branch label
  is held to 22 characters (was 31) so `<branch>--<project>-<scope>` fits with a 30-character project name.
- **A project's name is unique in its team alone.** The address is no longer the bare name, so two teams may
  both have `shop`. Finding a project from a Weft host uses the scope in that host, not the name alone.
  Decision 0041's "unique on the platform" rule is superseded for names; teams, servers and tokens stay as it
  said.
- **DigitalOcean Domains is a `Dns` publisher**, beside the built-in name server, Cloudflare and Route 53
  (decision 0050). The operator's token (`WEFT_DIGITALOCEAN_DNS_TOKEN`) publishes A/AAAA for Weft's names in
  the zone that holds `WEFT_PLATFORM_DOMAIN` / `WEFT_PREVIEWS_DOMAIN` (already delegated to DigitalOcean for
  `weft.cx`). Names are still published in one place only. The reconcile loop already points each name at the
  app's server or the team's edge address, and removes it when the project is gone — including when a project
  moves or edge mode toggles.
  Changed 21 December 2026: DigitalOcean keeps no owner beside a record, so a name is Weft's by a TXT mark, and each
  record is a call of its own. The mark was made after the addresses and removed before them, so a control plane that
  stopped, or DigitalOcean failing, between the two left an address that looked like the operator's own: never moved,
  never taken down, pointing at a server someone else may rent next. The mark is now the first made and the last
  removed, a name with a mark and no address is listed and finished by the next pass (`specs/tla/Names.tla`), and the
  token is said to need `domain:delete` too, without which no name moves or goes. Route 53 changes a name in one
  batch and Cloudflare marks each record itself: neither had the gap, and the same test holds all three. An address
  left before this has no mark and Weft cannot tell it from yours: look once for A and AAAA records in the shape of
  Weft's names with no TXT beside them, and remove those of projects that are gone.
- **HTTPS stays HTTP-01 per host** on the router (decision 0018): once DNS answers, ACME issues for
  `<project>-<scope>.weft.cx` as it does for any other name in the routing table. Verified custom domains still
  win as the shown production URL and the uptime target (canonical domain).

## Consequences

- Existing free URLs under the old platform domain stop being the project's address when the operator points
  `WEFT_PLATFORM_DOMAIN` at `weft.cx`; that cutover is deliberate for the hosted control plane.
- Call sites that built `<project>.<domain>` or looked a project up by name alone from a host take the scope
  too. Preview sign-in, abuse reports and Vercel-compat env URLs are among them.
- Long branch names that fitted in 31 characters and not in 22 get a new truncated label (with the same
  short-hash rule as before); their preview URLs change with the domain cutover.
- Changed 21 December 2026: a branch name of two characters (`qa`, `v2`) gets the short hash too: `qa-<hash>--shop-<scope>`.
  As `qa--shop-<scope>` it had hyphens third and fourth, where RFC 5890 reserves a label for `xn--` and its like, and
  public authorities refuse to certify it: with a certificate for each preview by HTTP-01, that preview never got HTTPS.
  The address Weft gives out for it changes once; the one it had goes on answering, as it did (over HTTPS where a
  wildcard certificate covers the previews domain).

Changed 21 December 2026: a project was found from the scope in a host by reading every project, for anyone who asked for a
preview's sign-in page or sent a report, and from a custom domain by reading every domain. An index on what a scope is made
from finds the one (migration `projects_by_scope`, `project_scopes.rs`), and `DomainStore::holder` the project of a
domain. No store finds a project by its name alone any more: the operator says whose they mean (decision 0089). `cargo
xtask check` refuses a query that reads a whole table until it is listed with who can ask for it, and one that names a
project with no team.
