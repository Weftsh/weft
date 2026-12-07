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
  A release is cut by renaming `## Unreleased` to its version and date in a commit; the Release workflow refuses a
  version with no section of its own and uses that section as the release's notes (`tools/release-notes.sh`).
- **The gate.** What a user is promised is written down in two places: the scenarios in `specs/features` and the
  operations in `crates/contracts/src/catalog*.rs` (CLAUDE.md, "From a feature to main"). A change to either that
  leaves `CHANGELOG.md` as it was is refused by `cargo xtask affected` and CI, as any other gate: the change says
  what it gives users where they will read it. `cargo xtask check` holds the file's shape (an `## Unreleased`
  section first, each other heading a version and a date).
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
- **The OpenAPI document** is generated from `weft_contracts::OPERATIONS`, the one contract the API, CLI and MCP
  are held to: each operation's path, method, inputs (path, query or body), summary, what a token needs, and what
  it answers, with the answer's schema derived from the contract's own types (utoipa). A test holds the committed
  document to the contract, as the reference and the SDK's operations are held; the control plane serves it. It
  lands in commits of its own after the rest.

## Checked

- `cargo xtask` units: the changelog's shape, the gate on a changed scenario or operation, and the CLA's rules
  through `tools/cla-check.sh` (a member passes; a contributor passes only when signed; a login is matched whole,
  case aside, as GitHub's are; a login that is not one is refused).
- `tools/release-notes.sh` against a changelog with two releases: the named release's lines and nothing else, and a
  failure for a version with no section.

## Consequences

- The first release, 0.1.0, is cut by renaming `## Unreleased`; until then the section says what it will hold.
- `CLA.md` is plain words modelled on the usual individual contributor agreements, and has not been read by a
  lawyer: it is to be reviewed before the first external pull request is merged, and the check makes no one sign
  until then without the maintainer seeing it, since a signature is a line in a pull request they review.
- A scenario reworded without changing what it promises still asks for a changelog line; one that says so is fine.
- Like every workflow a pull request starts, `cla.yml` runs the pull request's own copy of itself and of
  `tools/cla-check.sh`. The check is there so the maintainer need not look for a signature by hand; a pull request
  that changes either file is one they read for that before merging. Running the base branch's copy instead would
  take `pull_request_target`, which hands a fork's pull request a token that can write, for no gain here.
