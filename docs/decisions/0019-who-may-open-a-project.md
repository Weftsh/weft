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
