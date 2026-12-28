# 0129: Unslop's TypeScript rule packs on the web packages

Date: 2026-12-08. Status: accepted.

## Question

The PRD: "Unslop rule packs run locally and in CI: the TS packs from the unsloplabs npm org, plus a Rust pack
(clippy config + ast-grep rules) published alongside." The Rust side has had its clippy configuration in `.unslop/`
from the first commit; nothing ran Unslop's TypeScript packs. Which of their rules run on the web packages, from
where, and what is done with a rule that does not fit this repo?

## Decision

- **The published checker, `@unsloplabs/cli`, pinned exactly (0.7.1)**, a development dependency of the web
  workspace's root, run as the last part of `pnpm --dir web run lint` (`unslop check .` in `web/`). It runs wherever
  the web lint does: by hand, and in the gates beside clippy and the tests (decision 0128). It reads `web/` alone, in
  under a second.
- **Every rule its packs apply to these packages but two, failing on any finding** (`failOn: low`), configured in
  `web/unslop.config.json`. It leaves out the dashboard's static export (`dashboard/out/`) and what Astro and the
  site's tests build in `site/.astro/`, which `.gitignore` leaves out of git but the checker does not know as a
  build's folder.
- **Two rules are off, each with its reason in that file**, as the checker requires:
  - `base/architecture-declared`: the web packages' boundaries are declared once, under `packages` in the repo's own
    `architecture.json` (decision 0127), and checked with every import by `cargo xtask check`. A declaration in
    Unslop's format would be a second place to keep in step.
  - `base/e2e-suite-required`: the end-to-end suites are scenarios in `specs/features/dashboard` and
    `specs/features/site`, outside `web/` beside the Rust features, run by each package's Playwright (decision 0042).
    The rule looks only inside the folder it checks and takes no option to look elsewhere.

## Consequences

- The first run flagged the site's two Playwright files of code (`base/scenarios-in-plain-words`), which became
  plain-words scenarios first (`specs/features/site`, 7b8b323). With them gone it found seven things in five rules:
  the two rules above, two minified chunks of the dashboard's static export (left out), `site/tsconfig.json`, and a
  catch in each of the dashboard's log and metrics hooks.
- Two of those were the checker misreading code that was right, which Unslop is told of:
  - The hooks' catches set the error a person sees unless the page itself stopped the read
    (`if (!stop.signal.aborted) setError(...)`); `base/errors-reach-the-log` reads that guard as handing the error to
    something that may not be set up. They now return when the read was stopped and set the error after, which says
    the same and passes. A planted `any`, and the old catch put back, each fail the check.
  - `site/tsconfig.json` extends Astro's strictest settings, which turn `strict` on, but `base/strict-typescript`
    does not follow `extends` into a package; the file says `"strict": true` itself.
- Unslop's packages are under the PolyForm Internal Use License 1.0.0. pnpm fetches them from npm for whoever installs
  the workspace; nothing of them is in this repository or in anything Weft builds or ships.
