# 0144: A deploy file's `env` is the running app's, and its `build.env` the build's

Date: 2026-12-08. Status: accepted.

## Question

`vercel.json` can name variables in plain text two ways: `build.env` and the top-level `env`. Vercel no longer
recommends either, but a repository made for it may carry them. Weft gave both to the build and neither to the running
app, so an app that read a variable its `vercel.json` names in `env` ran without it. Who gets which?

## What Vercel does

Its CLI sends them to Vercel apart, read from the published `vercel` package (50.44.0, read and never run):
`vercel deploy` sends the top-level `env` (and `--env`) as the deployment's `env`, and `build.env` (and `--build-env`)
as its `build.env`. `vercel dev` gives the functions it runs `env` (beside `.env`) and builds `build.env` (beside
`.env.build`). Its guide to leaving the two keys
(<https://vercel.com/kb/guide/how-do-i-migrate-away-from-vercel-json-env-and-build-env>) reads them the same way: a
variable whose value differs "between build and runtime" needs two names once both move to the project's own
variables, which every build and function sees.

## Decision

- A deploy file's `build.env` is the build's alone, as before, and its top-level `env` the running app's alone, in a
  field of the deploy's own (`DeploySpec.env`) beside `build.env`. `platform.json`, which takes `vercel.json`'s keys,
  splits them the same way.
- The agent keeps the running app's beside Vercel's own variables for the revision, which its processes, its crons'
  commands and `weft run` read (decision 0139): over Vercel's, as `build.env` is over them in the build, and beneath
  the project's own variables, which win over both. An app from a Dockerfile gets them too, where its deploy file names
  them, but none of Vercel's.
- `weft dev` gives the app on the developer's machine the deploy file's `env` beneath the project's preview variables,
  as `vercel dev` gives its functions `env`.
- Like Vercel's own variables, they are not hidden in logs, which hide the project's: they are in the repository for
  anyone who reads it, and `platform.json` already warns of a name that reads like a secret (decision 0061).

## Consequences

A build that read a variable from the top-level `env` no longer sees it, as it never did on Vercel: such a variable
moves to `build.env`, or to the project's variables with `weft env set`, which both see. A revision an agent before
this one built keeps the variables it was built with: its app is given the deploy file's `env` from its next deploy.
