# 0128: ESLint and Prettier for the web packages

Date: 2026-12-08. Status: accepted.

## Question

The PRD's gates for TypeScript are "Prettier, ESLint, tsc strict, boundaries". tsc strict ran in every web package
from the start and the boundaries since decision 0127; neither ESLint nor Prettier ran anywhere. Which rules, over
what, and how does a first run land on a tree that was never held to them?

## Decision

- **One configuration for the workspace, at its root** (`web/eslint.config.mjs`, `web/.prettierrc.json`), with the
  tools as the workspace root's development dependencies, pinned as every package pins its own.
- **ESLint**: ESLint's and typescript-eslint's recommended rules everywhere; Astro's in the marketing site; React's
  hooks rules, the React Compiler's among them (purity, refs, state set in effects), in the dashboard and `web/ui`,
  where React draws. An argument a caller's signature or a Cucumber expression fixes but a function has no use for is
  named with a leading `_`. Rules that need type information are not on: they would run the type checker a second
  time beside each package's own `tsc`, for rules the recommended set does not need.
- **Prettier**: its defaults but for a line of 120 characters, the width the code was already written to (100 would
  have rewritten 190 files, 120 rewrote 114, most of them a few lines each), with Astro's plugin for `.astro`.
  The files the contract writes (`web/sdk/src/operations.ts`, `marketplace-operations.ts`, `operator-routes.ts`) are
  left alone: a test holds them word for word to what the contract writes, and Prettier would rewrite them.
- **What a build or a tool writes is left out** of both, as each package's `.gitignore` leaves it out of git.
- **`pnpm --dir web run lint`** runs both (`eslint . && prettier --check .`, and Unslop's checks after them since
  decision 0129); `pnpm --dir web run format` writes Prettier's layout and ESLint's fixes.
- **In the gates, a step of its own** (`web lint`, `xtask/src/web_lint.rs`), started beside clippy and the tests as
  Semgrep is and waited for after them, so a broken rule or a file out of layout fails a run before minutes of
  browsers. Run alone after the tests, its 15 seconds took the first run with every gate past its ten minutes, 2
  seconds short of its last scenario (`b47a2e4`); beside them it costs none. It runs when anything in `web/` changed (its configuration is there) or how the web gates run did; a
  Rust-wide input, or the control plane's HTTP layer the dashboard's features run against, leaves it alone, since
  neither tool reads them. Both take about 11 seconds over the workspace, too little to be worth reading only the
  files a change has.

## Consequences

- The first run found seven problems and one bug behind them. The metrics tab read the clock as it drew, which the
  React Compiler's rules refuse because React may draw a component again at any moment; it reads it through
  `useNow` now, every 20 seconds as the tab reads its metrics again. Read that way, a minute counted after the tab
  last read the clock would have fallen past the chart's last bar, so the chart ends at the newest minute counted
  when that is later (a test holds it). `Reveal` set its state in an effect and handed a form a callback that read a
  ref; it sets it as it draws, React's way, and finds its button by its id. Two values assigned and never read were
  dropped.
- Prettier's first run rewrote 114 files in a commit of its own, with nothing else changed in them, so a later
  `git blame` can pass over it (`git blame --ignore-rev`).
