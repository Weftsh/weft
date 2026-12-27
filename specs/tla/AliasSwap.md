# `AliasSwap.tla`

## What it models

A project's production alias (`crates/domain/src/alias.rs`): builds finishing ready, failed or skipped, two actors each
reading the alias and promoting or rolling back with a compare-and-set, a bounded rollback history, and image garbage
collection alongside

## What was checked

**Yes**, every CI run that touches a spec: every state of `AliasSwapMC` (98,191 of them: three revisions, two actors,
one revision kept for rollback), deadlock checking on. A collector deleting from what it read earlier must break

## What `AliasSwap` claims

- `ProductionIsReady`: production always points at a ready revision whose image exists.
- `RollbackAlwaysPossible`: every revision kept for rollback still has its image.
- `NeverDark`: once production points somewhere, it never points nowhere again.

The collector must decide each deletion against the alias as it is (`ProductionAlias::retains`, in the same
transaction as the delete). Deleting from the set it read earlier breaks both safety claims: a promote in
between makes it delete the image production now serves, or the one a rollback would return to.
`AliasSwapMC.must-fail.cfg` keeps that version.
