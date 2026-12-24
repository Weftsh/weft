# 0258: When a preview goes, and what never goes with it

Date: 2026-12-24. Status: accepted. Adds to 0007 (pushes), 0046 (the bucket) and 0109 (changed variables). Nothing is
built yet.

## Decision

A branch's deployments are **removed** in one step, by a person or 7 days after GitHub said the branch was deleted. A
removed one that production neither serves nor can be rolled back to (`ProductionAlias::retains`) is **gone**, for good.
Only then is its build deleted, from the servers and the team's bucket.

1. **After 7 days, and at once by hand.** A link in a merged pull request is opened a while longer; who removes one by
   hand wants it away now.
2. **The deployment's line and build log stay**, with when it was removed and by whom: they are small, and say what was
   there. Its address, processes, variables on the server, caches and build go.
3. **Production is never touched.** What it keeps loses only its branch's address, and its build goes once production
   cannot go back to it: cleaning up must not make a rollback fail. One that is gone cannot be promoted, as its build
   may be deleted at any moment.
4. **A removal takes only what was there when it was asked for**: nobody meant one made later. It names the newest it
   takes, never only the branch.
5. **A push calls a waiting removal off**, also one that builds nothing: the branch is there again. Its address is made
   from its name, so it is the same.
6. **The production branch has no preview to remove**: what it deployed is production's. A branch that used to be it has
   one.
7. **Whoever may deploy a branch may remove its preview**, agent tokens too: they can replace it already, and a deploy
   brings it back.
8. **A removed deployment keeps its `status`** and gains `removed_at` and `removed_by`: installed CLIs refuse a status
   they do not know.

## What the model settled

TLC finds a fault in `specs/tla/PreviewRemoval.tla` when any of these is done otherwise.

- A removal moves the production alias's version on. A promote reads the alias, then the deployment, at every try; today
  it reads the deployment first, and would miss a removal between the two.
- A push calls a removal off as it arrives, and again in the transaction that writes its deployment.
- A changed variable deploys no preview whose removal waits: nothing would ever take the new one. It keeps its old
  values, and the answer says so.
- One transaction takes a removal that is due and removes the deployments.
- The bucket is cleared twice, a day apart. The day begins with the first pass that finds the deployment gone, not with
  its removal: production may keep one for weeks, and its archive be sent just before it lets go.

## What is accepted

- GitHub does not promise the order of its deliveries. A deletion that arrives after the push that brought the branch
  back takes the preview 7 days later, unless the branch is pushed again before that. A push that arrives after the
  deletion, or again after the removal, brings the preview back until it is removed by hand or the branch is deleted
  again.
- What a person deploys by hand during the 7 days stays until a person removes it.
- A deletion that never arrives removes nothing.
