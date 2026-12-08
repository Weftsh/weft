# 0122: What the CLI prints and the API answers are held whole as insta snapshots

Date: 2026-12-08. Status: accepted.

## Question

The PRD's testing strategy has a snapshot level, on every pull request, with insta: "API responses, generated
contracts, CLI output". The generated contracts were already held: `docs/openapi.json`, the agent skill's
`skills/weft/reference.md` and `web/sdk`'s list of operations are each written by a test with `WEFT_WRITE=1` and
compared byte for byte otherwise. The API's answers were held field by field to the OpenAPI document, which says what
shape an answer has but not what it says, and the CLI's output only by the lines its tests chose to check. A change to
a message, a column or a field's value could pass every gate. How are they held, and where?

## Decision

- **insta, in the features crate** (`crates/features/src/snapshots.rs`, snapshots in `src/snapshots/`). A tour of the
  commands a person meets first (projects, variables, domains, deploys, bypass and agent tokens, servers, the
  firewall, access, the activity log, a refused command and one that is not a command) runs in-process against the
  real control plane, its stores, clock and ids in memory as the features have them, and each command's exit code,
  output and errors are one snapshot. Then every read the contract offers on the team or on one project
  (`OPERATIONS`, each `GET` whose path names nothing but a project) is asked of the API itself, and its status and body
  are another. A read added to the contract gets its snapshot without anyone writing it.
- **The same every day.** The control plane's clock is fixed and its ids count up. A command that says how long ago
  something was reads the wall clock, so the CLI gained `weft_cli::run_at`, which runs a command as if at a given
  time; the tour runs at five minutes past the control plane's start. The control plane's port, which the system
  chooses, is written as `<port>`.
- **The generated contracts stay as they are.** They are files people and programs read where they are (the API
  serves `docs/openapi.json`, an agent reads the skill, the SDK imports its list), which a `.snap` file, with insta's
  header, could not be. Their tests are snapshot tests already, and written again the same way.
- **Kept honest.** A snapshot no step writes any more fails the test until it is removed, so the folder holds only
  what the tour says. On CI, insta fails a snapshot that differs or is missing and writes nothing. After a change meant
  to change them: `INSTA_UPDATE=always cargo nextest run -p weft-features snapshots`, then read the diff before
  committing it.

## Consequences

- A change to what a person or a script reads from Weft shows in review as a change to a snapshot, word for word.
- The test runs whenever the features run, that is whenever the CLI, the control plane or anything under them changes.
- What it does not hold: answers that need a server to have run something (build logs, metrics, whole logs), which
  the features check by what they say; and the dashboard, whose Playwright features read its screens.
