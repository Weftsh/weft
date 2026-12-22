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
    production's values; a bypass token, made (`BypassScope`) or revoked (`BypassToken`), when it opens
    production.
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

## Changed 21 December 2026: one reading of a request

The check in front of every route read a request on its own terms, and the handler behind it on others: a pull's
`environment` and a set's `environments` were one name to the check, which took whichever it found, and the handler
passed the other over. A previews token that set a variable with `"environment": "preview"` beside no `environments`
was let through and set production's value; so did a copy with the names the other way round, and a body sent as a
JSON list (`["previews-and-production"]`), which serde fills a type from in order and the check could find no name in.

- **A guard decided by the request names the one input it is decided by** (`Guard::Environments("environments")`), an
  input its own operation takes: a test over the contract holds it (`crates/contracts/src/catalog_tests.rs`), and that
  every write which says what it touches is guarded by that input or needs production's reach whatever it says.
- **A request to an operation is read once, before the check** (`bins/control-plane/src/inputs.rs`), and refused
  with `400 invalid_input` where the check and the handler could read it apart: a field or a query parameter the
  operation does not take, one sent in the query where the body is read (or the other way round), one said twice in a
  query, and a body that is no JSON object. The check takes what it needs from that reading. An input it cannot read
  as text needs production's reach.
- **Every request type refuses a field it does not know** (`deny_unknown_fields`), and a test asks each operation's
  own handler what it reads and holds it to the inputs the contract lists. That alone would not do: serde still fills
  such a type from a list.
- **Who may notice**: a client of its own making that sent a field Weft never read is told so now, where it was passed
  over in silence. Weft's CLI, dashboard, MCP server and app SDK send only what the contract lists, and an older one
  sends fewer names, never others. A newer CLI asking an older control plane for something new is told so as well, once
  that control plane has this change, where it used to be done without it. What agents and the control plane say to each
  other stays tolerant (`crates/contracts/src/agent.rs`), as the two change releases at different times.

**Every project a request names is judged, not only its path's.** `env.copy_from` took its source by name in its body,
where the check did not look, so a token for one project's previews read another project's values by copying them into
its own. An input that names a project is known by its name in the contract (`Input::names_a_project`, held by a test
that no input's words speak of another project without it), and the check holds the token to each
(`bins/control-plane/src/scopes.rs`). A test asks every operation with another project's name in each such input. The
activity log says which project it was, as the entry's why (`from blog`).
