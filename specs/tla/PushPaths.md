# `PushPaths.tla`

## What it models

When a push may be kept as skipped because nothing on its project's deploy paths changed, so that no work stays out of
production without a word. The rule for what is compared is `push_base` in `crates/domain/src/push_base.rs`, held to this
by the table in its tests (decision 2516). The rest is still to come: the issue "A push that changed nothing on a
project's deploy paths is kept as skipped, and builds nothing" (#2508), and the step that keeps the skip (#2517).

One branch of one project, a preview's or the production branch, whose list names one of two files. Commits that change
the listed file, the other or both, each made on any before it, so a force push may take a change back; a push told
twice, late, or never answered; builds that end ready or failed in any order; production moving to a build after it is
ready; a deploy by hand, of any commit or of none; a person promoting, rolling back, or removing the preview by a
request that read the newest deployment some time before; and two pushes in hand at once. Each push takes three steps:

1. It reads the branch's deployments and what the branch serves. With one still building, or ready and production still
   to move to it, it deploys.
2. It asks GitHub what changed since **the commit the branch serves**, and keeps the answer. That is production's own
   deployment, whatever put it there, or a preview's newest ready one that was not removed. With none, a preview is
   compared with where the branch left the production branch, and the production branch deploys.
3. If the listed file changed, or GitHub cannot tell, it deploys. If not, one step looks whether the branch's newest
   deployment **and the one it serves** are still those it read, and writes the skip. If either is another, it deploys.

On the production branch, production's build of a promoted preview counts as a deployment of the branch, though it is of
another one: it changes what production serves. Both looks count it, the one for what is under way and the one for the
newest.

This is not the rule as #2507 first had it, which compared with the newest ready deployment, and looked only at the
newest one before it wrote. The model found a hole in each, and one more in "still building": the broken versions
`newest-ready`, `newest-only` and `not-yet-live` below are those.

## What was checked

**Yes**, every CI run that touches a spec: every state of `PushPathsMC` (97,504 of them: both kinds of branch, two
pushes in hand, three commits with the one the branch starts from, three deployments), with liveness. Eight broken
versions must break.

## What `PushPaths` claims

- `SkippedIsServed`: no push is written down as skipped while what the branch serves, or a build under way will make it
  serve, differs from the pushed commit in the listed file. A preview that serves nothing counts as the commit where it
  left the production branch; on a production branch that serves nothing, no push is skipped.
- `ServesTheLastPush`: once pushes stop and builds end, the branch serves the listed file as its last push has it,
  unless that push's build failed, or a person deployed something else or removed the preview after it, or holds
  production where they rolled it back to. So the work of a failed build comes out with the next push whose build ends
  ready.
- `DeploysForAReason`: a push deploys without asking GitHub only when a build or a promotion is under way or nobody can
  say what is served; on GitHub's answer only when the listed file changed or GitHub cannot tell; and after the answer
  that nothing changed only when somebody came between. A rule that never skips does not pass, at whichever of the
  three steps it deploys.
- `EachPushIsKeptOnce`: as Weft is done with a push, the branch's newest deployment is of its commit, skipped or not,
  and a push told twice adds none, also when both are in hand at once.

The broken versions, each in a `must-fail` config of its name, and each but the last against `SkippedIsServed`:

- `last-push` compares with the push before. One changes the listed file, and its build fails or is never made; the next
  changes the other file and is skipped, and the first one's work stays out.
- `ready-only` passes over a deployment that is still building. The push is as what is served, and is skipped; then the
  build ends, and the branch serves something else.
- `read-once` writes the skip without looking again. Another deployment came while GitHub was asked.
- `newest-ready` compares with the newest ready deployment, also where production serves another. A person promotes an
  older one; the next push is like the newer one, which production does not serve, and is skipped, where a deploy would
  have gone live.
- `newest-only` looks only at the newest deployment before it writes. A person promotes an older one while GitHub is
  asked: the newest is the same, and production serves another. On a preview, a removal does it: the request read the
  newest, then one was made that failed. The removal takes the one that was compared with and leaves the failed one,
  which is still the newest.
- `not-yet-live` passes over one that is ready and that production is still to move to. The push is as what production
  serves, and is skipped; a moment later production moves.
- `promoted-not-counted` passes over production's build of a promoted preview, as over one of another branch, whose name
  it bears. A person promotes a preview; a push that is as what production serves is skipped; then the build ends, and
  production serves something else. Counting it only among those under way, or only as the newest, breaks too.
- `never-skips` deploys whatever GitHub said, against `DeploysForAReason`.

Taken as given: the last word from GitHub is the one Weft wrote last, as in `PreviewRemoval.md`, so an older push that
is handled late counts as the last. GitHub's comparison is right or says that it cannot tell, and then the push deploys.
It lists what changed since the newest commit both are made on, which is right only when the commit served is in the
pushed one's history: after a force push back to an older commit it lists nothing at all, and without the look at the
history that push would be skipped (`SkippedIsServed` breaks). No answer is one that cannot tell, and may come at any
time. The deployments and what production serves are read as of one moment (`history` of the store), and the last look
and the write are one step beside all others that add a deployment, move production or remove a preview. Today only a
push's own write, a preview's deploy for a changed variable and the removal for a deleted branch hold the project's row
for that. A deploy by hand, a promote, a move of production and a person's removal do not, and #2517 sees to it. So are
a deploying push's look whether it is answered already and its write one step. With the look before the write, as
`deploy_push` has them today, a push told twice deploys twice when both are in hand at once (`EachPushIsKeptOnce`
breaks): #2517 brings the look into the store's step, and #2508 goes by what it says. A person's request that takes long
is a removal up to any deployment there is, as each was the newest once.

Not modelled: that `deploy_push` passes over a promoted preview's build as it looks whether a push is answered already,
so that one told again after a promote adds none, where the model deploys it again; which files a pattern names; how a
deleted branch's preview goes, and what calls that off (`PreviewRemoval`), whose pass removes as a person's request
does; two control planes that move production at once (`Deploys`, whose `RollbackHolds` is why nothing is claimed while
a rollback holds); and a build that the project's own rules skip on the server, which leaves what is served as a failed
one does.
