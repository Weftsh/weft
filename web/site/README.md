# weft.sh

The marketing site: Home, Pricing, Move from Vercel, and Tools (the Vercel → Weft savings calculator and the
vercel.json compatibility checker) that say one thing, Vercel simplicity on your own servers, and push one
action, Deploy with GitHub. The spec is the PRD's "Marketing site" section; the copy comes from the mockups
canvas (Marketing site page), and lives in `src/content.ts`. Keyless tool APIs under `/api/tools/*` are
served by **weft-control-plane** (Rust/Axum) and proxied by Caddy on weft.sh (see `.github/deploy/Caddyfile`);
local `tests/serve.mjs` proxies the same paths to a control plane Playwright starts.

The docs live at `/docs` (decision 0104): a quick start and a list of the guides, and each guide in the
repository's `docs/` (`guide.md`, `self-hosting.md`) rendered as it is written there, beside the list of its
sections. Their relative links are sent where they lead on the site or on GitHub (`src/docs-links.mjs`), and each
is served as Markdown too (`/docs/guide.md`), with the agent skill and the reference, all listed in `/llms.txt`.
Edit a guide in `docs/`, never here; the site's gate runs when one changes.

The look is its own (decision 0037): warm paper and ink, one clay accent, Newsreader for what is said and
Schibsted Grotesk for the rest, both self-hosted, and only when they are there for the first paint
(`font-display: optional`, decision 0010): whoever's connection is slower keeps fonts of their own, sized to take the
same room (`src/fonts.ts`), so nothing moves or wraps. Its one picture is a loom (`src/loom.ts`): in weaving the
weft is the thread carried across the warp, so the servers are the warp and each app a thread across them,
with a knot where it runs; the share picture draws the same loom. The other pieces are made of the product
itself: a push as the server reports it, a vercel.json with what Weft does with it in the margin, the bill
as a receipt. No stock images, no gradients, no cards in rows. Motion is movement only (never fading text),
and none for a visitor who asks for less.

```sh
pnpm --dir web install            # once (Node 22 from web/.node-version; `corepack enable` for pnpm)
pnpm --dir web/site dev           # http://localhost:4321
pnpm --dir web/site build         # dist/: static files
pnpm --dir web/site test          # the browser tests, against dist/ (build first)
pnpm --dir web/site lighthouse    # the Lighthouse gate, against dist/
pnpm --dir web/site share-image   # redraw public/og.png from src/content.ts after changing the headline
cargo xtask affected              # all of it, as CI runs it, when web/ changed
```

The browser tests and Lighthouse use `CHROME_PATH` (Google Chrome is at `/usr/bin/google-chrome` on
GitHub's runners and in this repo's sandbox).

## Settings (build time)

| Variable              | What it sets                                                                             | Default                    |
| --------------------- | ---------------------------------------------------------------------------------------- | -------------------------- |
| `PUBLIC_SIGN_IN_URL`  | Where every "Deploy with GitHub" and "Sign in" goes                                      | `/sign-in`                 |
| `PUBLIC_REPORT_URL`   | Where "Report abuse", in every page's footer, goes: the hosted control plane's `/report` | `/report`                  |
| `PUBLIC_POSTHOG_KEY`  | PostHog project key; without it nothing is sent anywhere                                 | none                       |
| `PUBLIC_POSTHOG_HOST` | PostHog API host                                                                         | `https://us.i.posthog.com` |

## What it promises, and where that is checked

Each promise is a scenario in plain words, run in Chrome by Playwright against the built pages (`pnpm test`;
the steps are in `tests/steps`).

| Promise (PRD)                                                                                                                                  | Checked by                                                                           |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| One call to action, the same words everywhere; "No card until your first app is live" beside each                                              | `specs/features/site/pages.feature`                                                  |
| Every call to action sends `cta_click` (id, label, page, position)                                                                             | `specs/features/site/pages.feature`                                                  |
| UTM parameters and the referrer go with the visitor to sign-in                                                                                 | `specs/features/site/pages.feature`                                                  |
| Price on the home page; an FAQ that answers the five objections                                                                                | `specs/features/site/pages.feature`                                                  |
| Social proof slots stay empty until there is real proof                                                                                        | `specs/features/site/pages.feature`, `src/content.ts` (`PROOF`)                      |
| Hero headline and CTA wording A/B tested with PostHog flags (a flag's `{"text": ...}` payload)                                                 | `specs/features/site/pages.feature`                                                  |
| axe clean, at desktop and phone widths; no sideways scrolling on a phone                                                                       | `specs/features/site/pages.feature`                                                  |
| Lighthouse performance and accessibility ≥ 95, LCP under 1.5 s on mobile                                                                       | `tests/lighthouse.mjs`                                                               |
| Nothing fetched from another host without an analytics key                                                                                     | `specs/features/site/pages.feature`                                                  |
| Every page its own title (65 characters at most) and description (70 to 160), as search results show them                                      | `specs/features/site/pages.feature`                                                  |
| A shared link shows the share picture (`public/og.png`, drawn from the copy, never edited by hand)                                             | `specs/features/site/pages.feature`                                                  |
| The docs at /docs: each guide rendered from `docs/`, every link in it leading somewhere real, its sections listed, and served as Markdown      | `specs/features/site/docs.feature`                                                   |
| Vercel → Weft calculator + vercel.json checker; `POST /api/tools/*` on control plane (Caddy proxy); llms.txt; URL restore / PNG receipt        | `specs/features/site/tools.feature`                                                  |
| The bill, compose, .env and cron tools: every command they give is one `weft` takes, no secret is in one, and nothing typed is sent            | `specs/features/site/tools.feature`, `src/tools/**/*.test.ts`                        |
| A terminal on a page shows what the command printed: captured into `src/data`, never written into the page                                     | `xtask/src/site_copy.rs`                                                             |
| An app of the marketplace has a page only once something is decided of it or it can be installed; llms.txt and the sitemap list the same pages | `specs/features/site/marketplace.feature`, `src/content-marketplace-details.test.ts` |
| UI/API guardrails: no UA-default buttons, no 4xx/5xx XHR, no console/`pageerror`, no sideways scroll at six widths (WEF-84)                    | `specs/features/site/guardrails.feature`, `@weft/guardrails`                         |
| The header on one line from 1180px, in the web fonts and in what stands in for them, which takes the same room                                 | `specs/features/site/guardrails.feature`, `@weft/guardrails`                         |
| No word run into the code or the link beside it; no button wider than its own words, but a plan's                                              | `specs/features/site/guardrails.feature`, `@weft/guardrails`                         |
| An address with no page answers 404, with a page that says so and leads on; no search engine is sent there                                     | `specs/features/site/not-found.feature`                                              |

## Since launch

The site has been live at `https://weft.sh` since 0.1.0, beside the dashboard and control plane at
`https://app.weft.sh`. What was open before launch, and where it stands:

- **Placeholders from the mockups**: the Teams price had no decided figure, and the Pricing page now says
  "No price yet" there instead of the mockups' `[Team price]`. No page ships bracketed placeholder copy;
  `pages.feature` checks every built page for it. Whether autoscaled servers count toward the bill is settled
  (decision 0087): the Pricing FAQ says they do.
- **Links**: the build sets `PUBLIC_SIGN_IN_URL=https://app.weft.sh/v1/auth/github` (the control plane's GitHub
  sign-in; the dashboard has no `/sign-in` page) and `PUBLIC_REPORT_URL=https://app.weft.sh/report`. The
  Teams plan's "Ask on GitHub Discussions" opens the repository's discussions: no address to write to is published.
- **Claims the copy makes.** The copy promises what the PRD plans for v1. Listed as not built when the site was
  written: functions, middleware and image optimization, autoscaling on DigitalOcean, Hetzner and Vultr,
  installing over SSH, and free app subdomains. Met since then: framework detection (decision 0011), crons that
  run (0012), GitHub sign-in and previews protected by it (0013, 0014), importing from Vercel with a token
  (0015), and the rewrites, redirects and headers the page promises.
- **Analytics consent**: PostHog runs with its defaults (a first-party cookie) once a key is set. Whether
  EU visitors need a consent prompt first is open.
- **Deploying it**: `vercel.json` here is its deploy configuration, and the project names this directory as
  its root: `weft projects create weft-sh --repo weftsh/weft --root-directory web/site`. The build needs
  Node 22 and pnpm (`corepack enable`).
