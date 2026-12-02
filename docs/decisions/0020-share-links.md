# 0020: Expiring share links

Date: 2026-12-02. Status: accepted.

## Question

The PRD's policy table: "Expiring share links | Default No | For reviewers without GitHub; signed,
time-boxed." How does a team member make one, what does it open, and how is it stopped?

## Decision

- **A project lets share links in like anyone else**: `weft access allow shop share-links` (off by default, as
  the PRD has it), and `weft access deny shop share-links` stops every link at once on the routers' next
  refresh, within seconds.
- **`weft share <project> [--branch <branch>] [--days <n>]`** makes a link to that branch's preview (main's
  unless named), lasting 7 days unless said, 30 at most. It is an operation in the contract, so the API and
  MCP have it too. A project that does not let share links in makes none, and says how to turn them on.
- **The link is signed by the control plane** with the key it signs preview grants with, and says only which
  project it opens and until when (`weft_contracts::ShareLink`). It is a different shape from a grant, so
  neither can be read as the other. Routers get the public key in every routing table, with or without GitHub
  sign-in.
- **The router takes it at `/.weft/share?link=…`** on a preview host of that project, keeps it in a cookie of
  that host until it runs out, and decides every request with the project's policy, as for anyone signed in.
  Share links open previews only: never a protected production.

## What this leaves for later

- Revoking one link and not the others, which needs the routers to know each link (as bypass token digests).
- Saying who made each link, and when it was used, in the audit trail.
