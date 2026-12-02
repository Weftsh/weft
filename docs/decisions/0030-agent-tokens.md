# 0030: Tokens for agents: one project, previews or production, until a set day

Date: 2026-12-02. Status: accepted.

## Question

The PRD's "Agent-safe writes" asks for "scoped, expiring tokens (per project, per action class: previews vs
production vs billing); every audit entry records human vs agent token", its CLI lists `tokens`, and its
acceptance list says "An agent token scoped to previews cannot touch production". Until now a token was the
operator's (`WEFT_TOKEN`) or a member's personal token from `weft login`, and either could do anything. What
may a token made for an agent do, and how is that held?

## Decision

- **`weft tokens create --name <name> --project <project> [--reach previews|production] [--days N]`** makes a
  token for an agent, shown once and kept as a digest like every other token (0013). It reaches one project:
  `--project` is required, so the narrow token is the easy one. `--reach` is `previews` unless the person
  says `production`. It works for `--days` days, 30 unless said, at most 365, and never after. `weft tokens
  list` shows each token's id, name, reach, whose it is and when it stops; never the token. `weft tokens
  revoke <id>` stops it on its next request.
- **An agent token acts for whoever made it**: a member's stops when they leave the team, as their own
  tokens do; one made with the operator's token is the operator's.
- **Every operation in the contract says what it needs (`Guard`)**, so a new operation cannot be added
  without saying so, and the check is one layer in front of every route, not code in each handler:
  - `Anyone`: who a token is (`auth.whoami`).
  - `Team`: the team's own things: members, servers, clouds, tokens, new projects, imports, the project
    list and the activity log. A person's token or the operator's only, never an agent's: an agent cannot
    make itself another token, add a member or reach a server.
  - `Read`: reading a project. Any agent token that reaches the project.
  - `Production`: changing what production serves or who may open it: promote, rollback, domains, access
    rules, share links, the project's settings, removing a variable (it goes from every environment).
  - Decided by the request: a deploy (`Branch`) is production's when it deploys the production branch; a
    variable set (`Environments`) when it sets production's value; a pull (`Environment`) when it reads
    production's values; a bypass token (`BypassScope`) when it opens production.
  A dry run needs what the change needs: it shows production's plan and its variables' names.
- **A refusal is `403 forbidden`** (exit code 4, as a refused token), saying what the token reaches and what
  the request needed, so an agent can tell its person what token to make.
- **The audit trail names the agent token and whose it is** (`agent token claude (tok_3) of alice`), and the
  event of each operation says `by: agent`; a person's changes stay under their login.

## Why

- Per project and previews by default: an agent working on a branch needs to deploy it, read its logs, set a
  preview variable and open the preview with a bypass token, and nothing that a visitor of production would
  see. A leaked agent token then costs a preview, not the shop.
- The guard is in the contract because the contract is where an operation is born: a struct field cannot be
  left out, so default-deny is a compile error rather than a review comment.
- Expiry is required, not optional: a token nobody remembers is the one that leaks.

## What this leaves for later

- **Billing** has no surface yet; its class joins when the hosted product's billing does.
- Tokens across several named projects, or the whole team, for agents that work on a monorepo: one token per
  project until someone needs more.
- Personal tokens from `weft login` still do not expire; they last while their person is a member.
