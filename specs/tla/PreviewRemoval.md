# `PreviewRemoval.tla`

## What it models

When a branch's preview goes, and that nothing production needs goes with it (decision 0258). Built so far: a removal's
own step, `remove_branch` of `crates/ports/src/deployments.rs`, and the routing tables, both held to it by
`crates/testkit/src/deployment_store_removed.rs` for the fake and Postgres, and by `tests_removed.rs` on Postgres beside
other writers; a person's or an agent's request, which reads the newest and removes up to it (`remove_preview` of
`crates/application/src/previews_removing.rs`), held to it by `previews_removing_tests.rs`, with a deploy after each of
its reads; and what a promote, a rollback and a build that ends make of a removed deployment (`promotable` of
`crates/application/src/promoting.rs`, `go_live_if_newest` of `deployments.rs`), held to it by
`deployments_removed_tests.rs`, with a removal after each of their reads, and by `builds_removed_tests.rs`; and GitHub's
deletions, pushes and changed variables with the pass 7 days on (`crates/ports/src/deleted_branches.rs`,
`bins/control-plane/src/http/github_deleted.rs`, `bins/control-plane/src/deleted_branches.rs`), held to it by
`crates/testkit/src/deleted_branches.rs` for the fake and Postgres, by `tests_deleted_branches.rs` on Postgres beside
pushes and other control planes, and by `github_deleted_tests.rs`; and the bucket's passes
(`crates/ports/src/bucket_passes.rs`, `crates/application/src/bucket_clearing.rs`, and `may_keep` of `sealing.rs`), held
to it by `crates/testkit/src/bucket_passes.rs` for the fake and Postgres, and by `bucket_clearing_tests.rs`, with
anything between the steps of two passes: pushes of a new commit, of one the branch had, delivered twice, or that build
nothing, each calling a waiting removal off, looking and writing its deployment as separate steps; GitHub saying the
branch was deleted, once or twice, and 7 days passing; a person removing the preview, deploying the branch by hand or
changing a variable; builds that end after their deployment was removed; promotes and rollbacks that read the alias,
then write it; a preview promoted, which production waits for a build of its own of, and that build made again as a
variable changes; the server and the bucket's passes each deleting builds (which are gone, `gone` of
`crates/ports/src/deployments.rs`, is held to `Gone` by `deployment_store_removed.rs`), and an archive that arrives
late; two control planes, either of which may stop between two steps

## What was checked

**Yes**, every CI run that touches a spec, in six models: every state of `PreviewRemovalMC` (241,575 of them: GitHub, a
person and production, two deployments of the branch) and of `PreviewRemovalBuildsMC` (405,485: a person, production and
the builds), and, with liveness, of `PreviewRemovalGitHubMC` (22,345: without production), of `PreviewRemovalBucketMC`
(3,424: one deployment), of `PreviewRemovalPromoteMC` (7,726: a promoted preview) and of `PreviewRemovalPromoteAgainMC`
(15,458: its build made again, one control plane). Sixteen flawed versions must break: a removal by the branch's name
alone, after 7 days or as a person asks, a pass that trusts what it read, a pass that takes as much as a person's
request in hand, a push that calls a removal off only as it arrives, one that builds nothing and does not call it off, a
changed variable that deploys a preview whose removal waits, a push taken as delivered twice by a removed deployment's
commit, a removal a promote does not notice, a promote that reads the deployment before the alias, routing tables that
do not look at what was removed, a build deleted though production keeps it, a removal that marks production's build of
a promoted preview, such a build begun as removed as its preview is, a bucket cleared once, and one whose last pass is a
day after the removal

## What `PreviewRemoval` claims

What must never happen:

- `RemovedIsNotRouted`: no routing table names a removed deployment at its branch's address, and the branch does not fall
  back to an older one.
- `ProductionKeepsItsBuilds`: the build of what production serves or can be rolled back to is deleted neither from the
  server nor from the bucket.
- `GoneForGood`: a removed deployment that production does not keep is never one production is pointed at again. So a server
  or a pass may delete a build some time after it was told, without asking again, as `AliasSwap`'s collector may not.
- `TakesOnlyWhatWasThere`: a removal takes no deployment made after it was asked for, and nothing once the branch was
  pushed since, also by a push that builds nothing. Each is held to its own request.

And in the end:

- `DeletedGoes`: a branch that is deleted and not pushed again has no preview, but for one a person deployed by hand since.
- `PushedStays`: a branch whose last word from GitHub is a push that builds has a preview, unless its build failed or a
  person removed it since that push.
- `PromotedGoesLive`: production comes to serve the build of a preview a person promoted, whoever removes the preview
  meanwhile, unless that build failed or a person chose something else since. So does the build a changed variable makes.
- `GoneIsCleared`: a deployment that is gone has its build on no server and not in the bucket, also when it came late.

The flawed versions, each in a `must-fail` config of its name:

- `PreviewRemovalMC`: `by-name` takes a deployment made by hand during the 7 days, and `asked-by-name` one made after a
  person's request read the newest. `trusting` removes what it read as
  due, though a push called it off in between. `any-request` takes what a person's request in hand names. `quiet` has a push that builds nothing leave it waiting. `unnoticed`
  leaves the alias's version as it is, and `read-first` has a promote read the deployment before the alias: either way
  production is pointed at a deployment that is gone. `unfiltered` makes the routing tables without looking at what was
  removed.
- `PreviewRemovalGitHubMC`: `same-commit` takes the push that brings a removed preview back for one delivered twice, and
  builds nothing. `called-off-once` leaves a removal waiting that was written down while a push was in hand; the next
  deletion keeps it, and it names an older deployment, so the newest never goes. `redeployed` has a changed variable
  deploy the preview again while its removal waits: nothing takes the new one.
- `PreviewRemovalBuildsMC`: `hasty` deletes a build as soon as its deployment is removed.
- `PreviewRemovalPromoteMC`: `marked` has a removal mark production's build of the preview too. Removed while it builds, it
  is gone, and the promote is lost without a word.
- `PreviewRemovalPromoteAgainMC`: `copied` begins that build as its preview is now. Made again by a changed variable after
  the preview was removed, it is gone from the start, and production keeps the old values.
- `PreviewRemovalBucketMC`: `once` clears the bucket once, and `since-removal` counts the day until the last pass from the
  removal, which may be long over when production lets go: the archive arrives after either's last pass.

One spec, checked in parts, since all of it at once has over 19 million states: the builds read what is removed and what
production keeps, and decide neither, and production has no say in which previews go. A person's removal stands for the
pass's beside a promote: both mark by the same step.

Taken as given: an archive arrives within a day of its URL, which works for 15 minutes; a removal, the deletion that is
written down, and a push's deployment with the calling off are each one transaction. The last word from GitHub is the one
Weft wrote last: a deletion that arrives late, or a push, is not told from one that came in order (decision 0258). So
`DeletedGoes` says nothing of a deletion that arrives while the push before it is still handled: writing its deployment,
the push calls it off, and the preview stays until somebody removes it. A push whose control plane stopped was not
answered, and nothing is claimed of it. Two deliveries of one push handled at once may both deploy, as today. What
production is pointed at directly stands for its own build of a preview, or for a deployment from when the branch was
the production branch: `promote` takes no other (decision 0248). The model lets any deployment be one of those, and any
be promoted as a preview too. A build goes live as a promote does; `Deploys` says when one does, and `AppKeys` which
build a promote asked for again is answered with. One that production waits for is told of again until it is live.

Not modelled: the moment a project's production branch changes, two branches whose names make one address, a server that
lacks a build and makes it again (never one that is gone; one asked for just before is deleted as any other build is, as
the server asks again), the server's own routing table and processes, and a build that waits in the queue as
its deployment is removed.
