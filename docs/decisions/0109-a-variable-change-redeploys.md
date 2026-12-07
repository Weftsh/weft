# 0109: A change to a variable deploys again what runs

Date: 2026-12-07. Status: accepted. Changes decision 0006's "a change applies from the next deploy".

## Question

The PRD's "Lessons from Heroku" asks for "twelve-factor env vars, changed with one command, triggering a new
revision". Decision 0006 captured a project's variables per revision, as Vercel does, so a change reached nothing
until someone deployed again: `weft env set` said "it applies from the next deploy". What does a change deploy, and
what of a change made while a push builds, a rolled-back production, a folder's deploy, or a project with fifty
open branches?

## Decision

- **`weft env set` and `weft env unset` deploy again what each environment they touch runs.** Each deploy is a new
  revision of the same commit, built with the values as they are now, made and taken live as any deploy a person
  asks for (`Builds::redeploy` in the application, which deploys what `weft_domain::redeploys` chooses). The answer
  names each deploy made (`redeploys`, with its id and address), and anything left on the old values with why
  (`kept`). `--no-redeploy` (`no_redeploy` in the API, MCP and SDK) changes the variable alone, as before, for a
  person setting several variables who deploys once at the end. A dry run says what it would deploy, and deploys
  nothing.
- **Rebuilt, not the old build with new values.** Heroku's new release runs the same slug with new config; a build of
  Next.js, Vite or Astro writes `NEXT_PUBLIC_*`, `VITE_*` and `PUBLIC_*` variables into its output, so only a build
  takes them. Each project's build cache (decision 0079) makes that build the quick one: dependencies and the
  framework's cache from the build before.
- **Production's: the newest deploy of its branch.** A change made while a push builds deploys that push's commit
  again, never the older commit production still serves: a deploy that goes live after the push's would otherwise
  bring the old code back. A newest deploy that failed is deployed again too, since the variable may be what it
  lacked; one the project's own rules skipped (decision 0068) is not. While production is rolled back, it is the
  deploy production serves, and the new one waits for a promote, as every deploy does then.
- **Each preview's: its branch's newest deploy, for previews deployed in the last 14 days.** A preview nobody
  deployed in two weeks takes the new values at its next push, so a change does not rebuild every branch ever
  opened. Weft keeps two weeks of logs and metrics for the same reason.
- **What cannot be deployed again says so.** A deploy from a folder (decision 0096) has no commit, and its upload is
  gone once built: the answer says to deploy it again. Production whose branch was changed and not yet deployed
  (decision 0065) says to deploy that branch.

## Why

- One command to change a value and have it take effect is what the PRD asks for, and what a person changing a
  database URL or rotating a key expects; "applies from the next deploy" left a production running the old key until
  someone remembered.
- Going through the deploy a person makes keeps every rule that holds for one: placement, the build lease, billing's
  gate (decision 0087), rolling replacement with no dropped request, and a newer deploy going live after an older one
  (`specs/tla/Deploys.tla`), so nothing new can race.

## What this leaves for later

- A release with new values and no build, for runtime-only variables a project marks as such.
- A per-preview choice of which branches take a change.
