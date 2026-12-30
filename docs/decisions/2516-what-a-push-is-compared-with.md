# 2516: A push is compared with what its branch serves, and deploys whenever Weft cannot tell

Date: 2026-12-30. Status: accepted. For epic 2504.

## Question

A project with deploy paths skips a push that changed none of them (decision 2505). Changed since when? And what happens
when nobody can say?

## Decision

`push_base` (`crates/domain/src/push_base.rs`) says it, as the model `specs/tla/PushPaths.tla` does.

**What is compared with what.** The pushed commit, with the commit of the deployment its branch serves:

- The production branch: the one production serves, whatever put it there, a promoted preview's build too. After a
  rollback or the promotion of an older one that is not the newest ready one.
- A preview's branch: its newest ready one that was not removed. Production's build of a promoted preview is not the
  preview's.
- A preview's branch that serves nothing: where it left the production branch.

Never the push before it: the work of a build that failed, or of a push that was skipped, comes out with the next push
that deploys. A moved file counts for both places, the one it left and the one it came to.

**When Weft cannot tell, it deploys**, and the control plane's log says why:

- a deployment that may change what the branch serves is still being built, or is ready and production is still to move
  to it;
- production serves nothing yet, or what it serves is not among the project's deployments;
- what the branch serves came from a folder and has no commit (an older one that has a commit is not taken instead);
- what a preview's branch serves was made as production's, before the production branch changed;
- the commit served is no longer in the pushed one's history, as after a force push;
- GitHub lists 300 files, the most it says, does not answer within 3 seconds, or refuses.

**The skip is written only while nothing newer came.** `push_base` also gives the branch's newest deployment, whatever its
status, and the one it serves. The step that writes the skip looks whether both are still the same, and if not the push
deploys. On the production branch, production's build of a promoted preview counts as the newest.

**The order.** First what turns a push away without asking anybody: the project is stopped or taken down, auto-deploy is
off (decision 0203), branch previews are off, the push is held for the plan. Then the paths. `ignoreCommand` comes last, on
the server, for a push that got through (decision 0068).

## Where this is not the list in the issue

The issue took production's builds of promoted previews as the only ones of another branch that count, and passed over a
preview made as production's. The model's claim, that no push is skipped while the branch serves or will serve something
else, asks for more once a project's production branch was changed (decision 0065), which the model does not have:

- A build of the former production branch still goes live. While it is under way, a push to the new one deploys.
- What was built as production's still has its branch's address. An older preview in its place would be compared with, and
  not be what is served. The push deploys, and the branch has a preview again.

## The price

A push beside a build under way deploys although it may have changed nothing.

## Not chosen

- **The newest ready deployment, on the production branch too.** After a rollback, a push like the one rolled back from
  would be skipped (`newest-ready`).
- **`previous_commit`**, which `ignoreCommand` reads. It passes over a build under way and one with no commit, as Vercel
  does.
