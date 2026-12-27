# `Promotion.tla`

## What it models

Production pointed at a deployment whatever it was made as (decision 0036; `crates/application/src/promoting.rs`,
`crates/application/src/rebuilds.rs`): promotes and rollbacks between one made as production's and one made as a
preview, production moving or failing over to another server, or never placed, and each server asking to build again
what it is routed to and lacks, which none can for a preview deployed from a folder

## What was checked

**Yes**, every CI run that touches a spec: every state of `PromotionMC` (1,854 of them: three servers, three promotes,
two moves), with production's server always coming to have the build of what production serves where it can be built
again. A rebuild judged by what the deployment was made as alone, a promote that places nothing, and one that places a
folder's preview where it cannot be built, must break

## What `Promotion` claims

- `LiveIsPlaced`: what production serves is placed on one server, which runs its background jobs. A promote that
  places nothing (`must-fail-unplaced`) leaves a project whose first production was made as a preview on none.
- `BuiltWhereItRuns`: a server builds a deployment again only where an app it runs as is placed.
- `ProductionServes`: the server production is placed on comes to have the build. `must-fail-own` judges a rebuild by
  what the deployment was made as, and production's server never gets a promoted preview's. A preview deployed from a
  folder is left out: it has no commit, so a server production runs on already, or moves to, never has its build.
- `PlacedWhereItServes`: a promote that places production places it where the build is, or where it can be made.
  `must-fail-anywhere` places a folder's preview wherever production fits, where it never serves.
