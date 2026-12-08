# weft.sh

The marketing site: three static pages (Home, Pricing, Move from Vercel) that say one thing, Vercel
simplicity on your own servers, and push one action, Deploy with GitHub. The spec is the PRD's "Marketing
site" section; the copy comes from the mockups canvas (Marketing site page), and lives in `src/content.ts`.

The docs live at `/docs` (decision 0104): a quick start and a list of the guides, and each guide in the
repository's `docs/` (`guide.md`, `self-hosting.md`) rendered as it is written there, beside the list of its
sections. Their relative links are sent where they lead on the site or on GitHub (`src/docs-links.mjs`), and each
is served as Markdown too (`/docs/guide.md`), with the agent skill and the reference, all listed in `/llms.txt`.
Edit a guide in `docs/`, never here; the site's gate runs when one changes.

The look is its own (decision 0037): warm paper and ink, one clay accent, Newsreader for what is said and
Schibsted Grotesk for the rest, both self-hosted. Its one picture is a loom (`src/loom.ts`): in weaving the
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

| Promise (PRD)                                                                                                                             | Checked by                                                      |
| ----------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| One call to action, the same words everywhere; "No card until your first app is live" beside each                                         | `specs/features/site/pages.feature`                             |
| Every call to action sends `cta_click` (id, label, page, position)                                                                        | `specs/features/site/pages.feature`                             |
| UTM parameters and the referrer go with the visitor to sign-in                                                                            | `specs/features/site/pages.feature`                             |
| Price on the home page; an FAQ that answers the five objections                                                                           | `specs/features/site/pages.feature`                             |
| Social proof slots stay empty until there is real proof                                                                                   | `specs/features/site/pages.feature`, `src/content.ts` (`PROOF`) |
| Hero headline and CTA wording A/B tested with PostHog flags (a flag's `{"text": ...}` payload)                                            | `specs/features/site/pages.feature`                             |
| axe clean, at desktop and phone widths; no sideways scrolling on a phone                                                                  | `specs/features/site/pages.feature`                             |
| Lighthouse performance and accessibility ≥ 95, LCP under 1.5 s on mobile                                                                  | `tests/lighthouse.mjs`                                          |
| Nothing fetched from another host without an analytics key                                                                                | `specs/features/site/pages.feature`                             |
| Every page its own title (65 characters at most) and description (70 to 160), as search results show them                                 | `specs/features/site/pages.feature`                             |
| A shared link shows the share picture (`public/og.png`, drawn from the copy, never edited by hand)                                        | `specs/features/site/pages.feature`                             |
| The docs at /docs: each guide rendered from `docs/`, every link in it leading somewhere real, its sections listed, and served as Markdown | `specs/features/site/docs.feature`                              |

## Before launch

- **Placeholders from the mockups**, still open in the PRD: the Teams price (`[Team price]`) and whether
  autoscaled servers count toward the bill (the Pricing FAQ).
- **Links**: the dashboard's sign-in URL (`PUBLIC_SIGN_IN_URL`) and the control plane's report form
  (`PUBLIC_REPORT_URL`). "Talk to us" points at the repository.
- **Claims the product has to meet first.** The copy promises what the PRD plans for v1, and some of it is
  not built yet: functions, middleware and image optimization, autoscaling on DigitalOcean, Hetzner and
  Vultr, installing over SSH, and free app subdomains. Each needs to work, or its line needs to change,
  before the site goes live. Met since the site was written: framework detection (decision 0011), crons that
  run (0012), GitHub sign-in and previews protected by it (0013, 0014), importing from Vercel with a token
  (0015, from the CLI until the dashboard exists), and the rewrites, redirects and headers the page promises.
- **Analytics consent**: PostHog runs with its defaults (a first-party cookie) once a key is set. Whether
  EU visitors need a consent prompt first is open.
- **Deploying it on Weft**: `vercel.json` here is its deploy configuration, and the project names this
  directory as its root: `weft projects create weft-sh --repo weftsh/weft --root-directory web/site`. The
  server needs Node 22 and pnpm (`corepack enable`) for the build; TLS and DNS for weft.sh come with the
  product's TLS work.
