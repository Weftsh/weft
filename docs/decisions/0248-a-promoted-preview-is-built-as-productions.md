# 0248: A promoted preview is built again as production's

Date: 2026-12-23. Status: accepted. Changes what decisions 0036, 0040 and 0065 say of promoting a preview.

## Question

Promoting pointed production at any ready deployment and built nothing (decision 0040). A preview's deployment has the
previews' `WEFT_TOKEN` and variables in every process, so production that ran a promoted preview held the previews' key.
Weft sends production's background jobs with production's (decision 0057), and the app, checking as the guide says,
refused them all. Production's app is to hold production's key, and no preview ever is. How, when a deployment's
processes hold what it was built with, and one process may serve the preview and production both?

## Decision

- **Promoting a preview builds its commit again as production's.** `weft promote` makes a new deployment, production's
  from the start: the preview's branch and commit, production's variables, production's key, placed where production is.
  It goes live once it is ready, and production serves what it did until then, also if the build fails. The answer is
  that deployment, `building`, with `promoted_from` naming the preview.
- **It runs with production's variables**, never the preview's: a build writes some into its output, and a preview's
  database is seldom production's. That is what decision 0065 holds for every other build that goes live.
- **The preview stays the preview it was**, with its key, at its branch's address. The build made of it never answers
  there, nor after production has left it (`Revision::promoted_from`, `hostname::app_names`).
- **Decision 0040 stands for production's own deployments**, a promoted preview's build among them: a promote of one, or
  a rollback, builds nothing.
- **It is a person's choice from when they make it.** A rollback stops holding. The builds of production made before
  it wait for a person, still building or ready; a push made after it goes live as ever. A person's later promote or
  rollback passes over it, however late its build ends. Asked again meanwhile, it is the same build.
- **A preview with no commit is refused** (one deployed from a folder): there is nothing to build again. The answer
  says to deploy the same code to the production branch.
- **A rotation, or a changed variable, deploys again what was promoted**, when that is production's newest deployment
  (decisions 0109 and 0187), and not the production branch's code from before it.
- **An app that serves a promoted preview already goes on serving it as it was**, with its variables and its key, until
  someone promotes it again, rotates the key, changes one of production's variables or deploys. Each gives it
  production's. `weft app-key show`, and the Settings tab, say that it holds the previews' key and what to do. Weft does
  not do it unasked: that would swap a running production's variables, its database among them. A rollback to one is refused, and says to promote it.
- It needs what any new build needs: the team's plan (0087) and a project not taken down.

## Why

- Handing production's processes another key beside the same build would leave the previews' variables in production, need
  two processes of one deployment on every server that runs both, and work only with agents of a new release. A new
  deployment uses what is there: placement, moves, spreads and the key each deployment records (0187), so every copy that
  serves production holds one key.
- It costs a build's time, which the build cache (0079) shortens. Visitors are served throughout.

## What the model claims

`specs/tla/AppKeys.tla`, `AppKeysPromotedMC`: no copy of what production serves holds the previews' key; every copy holds
the key its deployment records; a promoted preview comes to be served unless a person chose something else since; and
what they chose since holds. `must-fail-alias` points production at the preview itself, and `must-fail-late` lets its
build go live over a later choice.
