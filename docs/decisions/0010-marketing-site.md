# 0010: weft.sh is a static Astro site in the monorepo, held to its own gates

Date: 2026-12-02. Status: accepted.

## Question

The PRD asks for weft.sh: three pages, one action, "a static Astro site deployed on Weft itself", with
Lighthouse, LCP, axe and analytics gates. How does it fit a repository whose gates are Rust?

## Decision

- **Where:** `web/site`, in the pnpm workspace `web/` that the dashboard, UI kit and SDK will join. Node is
  pinned in `web/.node-version`, pnpm in `web/package.json` (corepack), dependencies in `web/pnpm-lock.yaml`.
- **One source of words:** all copy in `src/content.ts`, from the mockups canvas; the call to action is one
  constant, so it cannot drift between pages.
- **Fast by construction:** no client framework; the stylesheet inlined; fonts self-hosted (Fontsource),
  preloaded and `font-display: optional`, so a late font never moves the page; PostHog loaded after the
  page has, and only when a key is set.
- **The funnel:** every element marked `data-cta` sends `cta_click`; UTM parameters ride on every
  sign-in link, and the referrer only for visitors who may be joined (decision 0028); for those, PostHog flag
  payloads (`{"text": ...}`) re-word the hero headline and every call to action, so an experiment needs no deploy.
- **Gates:** `cargo xtask` runs the site's gate when `web/`, `.github/` or `xtask/` change: build,
  Playwright tests (events, copy rules, attribution, axe at two widths, phone fit, no third-party
  requests), then Lighthouse on every page as a phone (performance and accessibility at least 95, LCP under
  1.5 s). CI sets up Node and pnpm only when the site can run; Chrome is the runner's own. Since 12 December
  2026, Lighthouse judges only the pages a change can move: a change to a guide alone, the page it renders at; to
  the agent skill alone, which the site serves as text, none (`xtask/src/site.rs`).

## Why

- Astro builds plain HTML, so the gates are met by what is not shipped rather than by tuning.
- One gate runner keeps "green locally means green in CI" true for the site too.

## Consequences

- The site's gate costs about 40 seconds, and only on changes that reach it.
- Deploying it on Weft: done by the project's root directory (`--root-directory web/site`), which landed the same day.
