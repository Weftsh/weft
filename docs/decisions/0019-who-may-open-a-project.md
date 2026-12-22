# 0019: Who may open a project: its own access policy

Date: 2026-12-02. Status: accepted.

## Question

The PRD's "Policy options per project": project team members (on by default), a GitHub organisation, a GitHub
team, named GitHub users, expiring share links, bypass tokens, and protecting production too (off by default).
Until now every project had the default: its team's members could open previews, and production was public.
How does a project say otherwise, and where is it enforced?

## Decision

- **A policy per project, named the way people write it**: `team-members`, `org:acme`, `team:acme/design`,
  `user:octocat` (`weft_domain::Grantee`). `weft access allow <project> <who>` and `weft access deny <project>
  <who>` change it, `weft access protect-production <project> on|off` asks for sign-in on production too, and
  `weft access show <project>` shows it; each is an operation in the contract, so the API and MCP have it too.
- **Kept with the project** (`Project::access`; in Postgres as that list and a flag), and sent to routers in
  the routing table, for projects whose policy is not the default.
- **The router decides every request with it** (`weft_domain::decide`), as it did with the default: the
  person's GitHub login, their organisations and teams as GitHub said when they signed in (carried in the
  signed grant), and the team's members as of the newest routes. A change reaches the next request once the
  server has refreshed its routes, within seconds; nobody has to sign in again to be let out.
- **The control plane's sign-in decides with it too**, so someone the policy keeps out is told so there, with
  the command that would let them in, rather than given a grant the router would refuse. It now accepts a
  project's production host and custom domains as well as its previews, when the project protects production.
- **Protecting production** gates the production host and every custom domain exactly as previews are gated.
  A bypass token reaches production only if it was made for previews and production.

## What this leaves for later

- Expiring share links for reviewers without GitHub.
- A switch for bypass tokens: they work while they exist, and revoking one stops it.
- Organisation and team membership is what GitHub said at sign-in, re-checked when the grant runs out (a
  session's length), not on every refresh as the PRD asks; that needs the control plane to ask GitHub again.
- Google and generic OIDC sign-in behind the same identity port.

## Changed 21 December 2026: what a router cannot read lets nobody in

A router that met one name of a kind it does not know, from a control plane of a later release, dropped the project's
whole policy and used the default, which lets in every member of the team: also where the policy had left the team out,
and where it had let two people in by name, who were then kept out. No kind has been added since the first release, so
no router has met one. It now keeps the names it can read, and the others let nobody in; a bypass token made for
something it does not know opens nothing, where it opened previews. A release that adds a kind of name says so: on a
server not yet on it, a project that names only that kind is closed to everyone. A control plane that cannot read a name
shows it as it is kept, and `weft access deny` takes it off in exactly those words; `weft access allow` refuses them.
