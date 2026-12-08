# 0068. Deploys the project's own rules skip

## Question

The PRD says vercel.json's `ignoreCommand` and `git.deploymentEnabled` are "honored per branch". Weft read both and
warned that every push built anyway. Vercel never builds a branch whose `git.deploymentEnabled` is off, and cancels a
build whose Ignored Build Step (`ignoreCommand`) exits 0. Only the build knows either, since both are in the
repository at the pushed commit. Which deploys do the rules apply to, how does a skipped one look, and what does the
command see?

## Decision

- The rules apply to a deploy a push started, and to nothing else. A deploy someone asks for (the CLI, the
  dashboard, the API, MCP) builds whatever the rules say, since asking is the person's own choice. Neither does a
  revision built again on a server that lacks it (decision 0039) look at them.
- The agent reads the deploy configuration once it has the code, as it always does. If the branch's deploys are off
  (`git.deploymentEnabled: false`, or the first pattern in its object that names the branch says `false`), the
  deploy is skipped. If not, and the configuration has an `ignoreCommand`, the agent runs it in the project's folder,
  in a container as every build command is, with the project's variables. Exit 0 skips the deploy; any other ending
  (another code, a signal, its time limit) builds it, as on Vercel. Its output is in the build's log.
- The command also gets the variables Vercel gives it and the scripts people write read: `VERCEL=1`, `CI=1`,
  `VERCEL_ENV` (`production` or `preview`), `VERCEL_GIT_PROVIDER=github`, `VERCEL_GIT_REPO_OWNER`,
  `VERCEL_GIT_REPO_SLUG`, `VERCEL_GIT_COMMIT_REF` (the branch) and `VERCEL_GIT_COMMIT_SHA`. git trusts the checkout
  whoever owns it, so `git diff --quiet HEAD^ HEAD ./` works in the container. A build's checkout holds the branch's
  last 10 commits, as Vercel's does, so `HEAD^` is there.
- A skipped deploy ends `skipped`: a fourth ending beside building, ready and failed, said so by the CLI, the
  dashboard, the API and the pull request's comment, with what skipped it ("vercel.json's git.deploymentEnabled turns
  off deploys of `docs`", or "`git diff --quiet HEAD^ HEAD ./` exited 0: vercel.json's ignoreCommand skips this
  deploy"). It never goes live, and production, and the branch's preview, serve what they served before. Its job
  succeeded: it did what it was asked. GitHub delivering the same push again deploys nothing while it is the branch's
  newest deploy, as for one that built (decision 0007).

## Consequences

- Unlike Vercel, a branch whose deploys are off still shows its push, as skipped, rather than nothing: the clone that
  tells the agent so is the only place Weft can read the file.
- `VERCEL_GIT_PREVIOUS_SHA` (the last commit Vercel deployed on the branch) was not given at first, and scripts that
  read it, such as `turbo-ignore`, fell back to `HEAD^`; decision 0139 gives it.
- A control plane from before this release refuses to read a skipped deploy, so control planes are updated before
  agents. An agent from before it builds every push, as it did. A CLI from before it cannot read a project's
  deployments once one is skipped ("unknown variant `skipped`"), and is updated to list them.
