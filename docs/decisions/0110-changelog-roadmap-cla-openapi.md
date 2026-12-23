# 0110: A changelog, a public roadmap, a CLA check and an OpenAPI document

Status: accepted, 7 December 2026

## Question

The PRD asks for four things a project open to the public keeps: "Keep a public roadmap and changelog" (Lessons
from Heroku), "Changelog and docs updated" among the quality gates, "Contributor License Agreement from the first
external PR", and API types with OpenAPI (utoipa) in `crates/contracts`. The repo had none of them (audit of 6
December, gap 20). What does each look like, and what holds it?

## Decision

- **The changelog** is `CHANGELOG.md` at the root: an `## Unreleased` section first, then one `## <version>
  (<date>)` section per release, newest first, each a list of what changed for someone using Weft, in their words.
  A release is cut by writing its section in a commit (below); the Release workflow refuses a
  version with no section of its own and uses that section as the release's notes (`tools/release-notes.sh`).
  Since 23 December 2026 it also refuses a changelog without the section of the newest release that is out
  (`tools/lib/release-before.sh`): 0.1.10 and 0.1.11 were released from branches nobody merged back, and `main` still
  had what they shipped under `## Unreleased`.
- **The gate.** What a user is promised is written down in two places: the scenarios in `specs/features` and the
  operations in `crates/contracts/src/catalog*.rs` (CLAUDE.md, "From a feature to main"). A change to either that
  leaves `CHANGELOG.md` as it was is refused by `cargo xtask affected` and CI, as any other gate: the change says
  what it gives users where they will read it. `cargo xtask check` holds the file's shape (an `## Unreleased`
  section first, each other heading a version and a date).
  Since 22 December 2026 it also refuses what a merge leaves there when both sides are kept: two entries with sixteen
  words in a row in common, and the end of an old wording under the entry that took its place.
- **Since 23 December 2026 only a release writes the changelog**, from what each change says in its commits. Every
  change had added its line in the same place: in one day 19 merges of `main` were settled by hand there, each a pull
  request without CI until then, and git put lines under a release that did not have them (#362) or brought released
  ones back (#314) without a conflict. Now:
  - A pull request says what it gives a user in the message of one of its own commits: `Changelog: <what a user can now
    do, or what no longer goes wrong>`, one line. `Changelog: replaces` drops the notes before it. This holds because
    every pull request goes in by a merge commit. A file for each change was the other way: it conflicts as little, and
    leaves files to gather and delete at each release, which a release cut from an older commit gets wrong.
  - The gate on a changed scenario or operation asks for such a line among the commits the newest `main` does not have.
    It fails when git cannot say. CI asks it once, in its plan job, which fetches the history's messages without their
    files (under a second); a push to `main` is not asked, since its notes came with what it merged.
  - `tools/lib/changelog.sh list <last tag> <commit>` prints each merged pull request with its notes, and those with
    none. The release's own commit writes `## <version> (<date>)` from it and names the pull request at each entry
    (`(#350)`). The Release workflow's first job refuses a section that leaves out a pull request with a note, or names
    one from another release: the writer is free in the words and not in what is there.
  - The way before holds until a release's section names a pull request, which is read from the file: a line under
    `## Unreleased` still meets the gate, and the first release cut this way takes in what stands there. From then on a
    change to `CHANGELOG.md` passes only when it adds a release's section and leaves the others as they were. The
    heading `## Unreleased` stays, with nothing under it.
- **The roadmap** is `ROADMAP.md`: the PRD's five phases and their gates, where each stands, and the work left,
  each line linked to the decision or issue that holds it. It changes when a phase's work does. weft.sh's footer
  links both files on GitHub, so they are public where people look.
- **The CLA.** `CLA.md` is the agreement: each contributor licenses their contribution to the project under terms
  that let it ship under FSL now, under the Apache License 2.0 when each release converts, and in the hosted
  service, and says it is theirs to give. A contributor signs it by adding their GitHub login to
  `.github/cla-signatures.txt` in their first pull request, so the signature is in the history beside the work.
  A workflow of its own, `cla.yml`, checks every pull request (CI's main job does not start for one that changes
  only docs, and a docs contribution needs a signature too): one from the repository's owners, members or
  collaborators passes, and any other passes only when its author's login is in the file as the pull request has
  it (`tools/cla-check.sh`). The check reads the author and their association from GitHub's event, through the
  environment, never into a script. No outside service is involved, so nothing about a contributor leaves GitHub.
- **The OpenAPI document** (3.1) is generated from `weft_contracts::OPERATIONS`, the one contract the API, CLI and
  MCP are held to: each operation's path, method, inputs (path, query or body, every body closed to fields it does
  not name), summary, what a token needs, its `weft` command and MCP tool, and what it answers. What it answers is a
  line per operation in `weft_contracts::answers::ANSWERS` (its statuses and the contract type of its body; a dry
  run's when that differs), held to `OPERATIONS` by a test. The schemas are derived from the contract's own types
  with utoipa, used only for that: the document is built as plain JSON, and utoipa's own document types are not
  used. Answers that carry the domain's types (what a deployment runs, a smoke test, a minute's totals) are
  described by mirror types in `crates/contracts/src/schemas.rs`, each held to its domain type by a test that
  sends values both ways, so the domain stays free of utoipa. `docs/openapi.json` is the document, held to it by a
  test (`WEFT_WRITE=1` rewrites it); the control plane serves it at `/v1/openapi.json` with no token: it says nothing
  the repository does not.
- **Held to the API, not only made from it.** A document generated from types can still be wrong about what the
  API sends: the wrong type named for an operation, a field skipped when empty but marked required. So every answer
  to an operation in the control plane's own tests (`call`, and the session tests' `send`) and in the Cucumber
  features (a layer in front of the control plane they run) is checked against the document's schema for its
  status, with a field the document does not name refused, and a refusal held to `ApiError`. A test fails, naming
  the operation and the field, when one does not fit.

## Checked

- `cargo xtask` units: the changelog's shape, the gate on a changed scenario or operation, and the CLA's rules
  through `tools/cla-check.sh` (a member passes; a contributor passes only when signed; a login is matched whole,
  case aside, as GitHub's are; a login that is not one is refused).
- `tools/release-notes.sh` against a changelog with two releases: the named release's lines and nothing else, and a
  failure for a version with no section.
- The OpenAPI document: one answer per operation in the contract's order; every `$ref` resolves; the checker refuses
  an unknown field, a missing one, a wrong type and a value fitting two shapes of a `oneOf`; a flattened minute fits.
  Holding answers to it: a whole control plane test run checks 864 answers and a features run 1,638, which between
  them give a success answer for every one of the 91 operations, and all fit. Naming the wrong type for
  `tokens.revoke` fails the control plane's tests: "DELETE /v1/tokens/tok_2 (tokens.revoke) answered 200 OK with
  what docs/openapi.json does not say: $: `taken_off` is missing".

## Consequences

- The first release, 0.1.0, is cut by renaming `## Unreleased`; until then the section says what it will hold.
- `CLA.md` is plain words modelled on the usual individual contributor agreements, and has not been read by a
  lawyer: it is to be reviewed before the first external pull request is merged, and the check makes no one sign
  until then without the maintainer seeing it, since a signature is a line in a pull request they review.
- A scenario reworded without changing what it promises still asks for a note; one that says so is fine.
- Like every workflow a pull request starts, `cla.yml` runs the pull request's own copy of itself and of
  `tools/cla-check.sh`. The check is there so the maintainer need not look for a signature by hand; a pull request
  that changes either file is one they read for that before merging. Running the base branch's copy instead would
  take `pull_request_target`, which hands a fork's pull request a token that can write, for no gain here.
