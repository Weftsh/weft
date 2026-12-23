# 0248: A promoted preview is built again as production's

Date: 2026-12-23. Status: accepted. Changes what decisions 0036, 0040, 0065 and 0139 say of promoting a preview.

## Question

Promoting pointed production at any ready deployment and built nothing (0040). A preview's processes hold the previews'
`WEFT_TOKEN` and variables, so production that ran a promoted one refused the background jobs Weft sends with
production's key (0057). How does production's app come to hold production's key, and no preview ever?

## Decision

- **Promoting a preview builds its commit again as production's**: a new deployment with the preview's branch and commit,
  production's variables and key, placed where production is. It goes live once it is ready; until then, and if it fails,
  production serves what it did. The answer is that deployment, `building`, with `promoted_from` naming the preview.
- **Production's variables, never the preview's** (as 0065 has it): a build writes some into its output, and a preview's
  database is seldom production's.
- **The preview stays as it was**, with its key, at its branch's address. The build made of it never answers there
  (`hostname::app_names`), so its `VERCEL_URL` and `VERCEL_BRANCH_URL` are production's address.
- **0040 stands for production's own deployments**, such a build among them: promoting one, or a rollback, builds nothing.
- **It is a person's choice from when they make it.** A rollback stops holding. Production's builds from before it wait
  for a person; a later push goes live as ever, and a later promote or rollback passes over it. Asked again, it is the
  same build while that one will still go live. Once production was deployed after it, it is built anew; a newer build
  that failed does not count.
- **A preview with no commit is refused** (from a folder): deploy the same code to the production branch.
- **A rotation, or a changed variable, deploys again what was promoted**, when that is production's newest deployment
  (0109, 0187).
- **An app that already serves a preview goes on so**, until someone promotes it again, rotates the key, changes one of
  production's variables or deploys. Weft does not do it unasked: that would swap a running production's database.
  `weft app-key show` and the Settings tab say so and give the command (`production_serves_preview`).
- **A rollback passes over such a preview**, to the newest deployment of production's own. With none left it is refused,
  and says to promote the preview.
- It needs what any new build needs: the team's plan (0087) and a project not taken down.

## Why

- Another key beside the same build would leave the previews' variables in production, need two processes of one
  deployment on servers that run both, and work only with new agents. A new deployment uses what is there: placement,
  moves, spreads and the key each deployment records (0187).
- It costs a build's time, which the cache (0079) shortens. Visitors are served throughout.

## What the model claims

`specs/tla/AppKeys.tla`: no copy of what production serves holds the previews' key; every copy holds the key its
deployment records; a promoted preview comes to be served unless a person chose something else since, and that choice
holds. Each `must-fail` breaks one: `alias` (production at the preview itself), `late` (its build goes live over a later
choice) and, in `AppKeysPushedMC`, `reuse` (a promote answered with a build that a later deploy passed over).
