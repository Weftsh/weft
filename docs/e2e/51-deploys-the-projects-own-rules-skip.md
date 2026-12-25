# 51. Deploys the project's own rules skip

The stack's control plane and agent on the new build (migrations 0036 and 0037 applied). `acme/skipper`, a repository
made for the run: its build copies `src/page.html` to `public/`, and its vercel.json turns off `docs/*` with
`git.deploymentEnabled` and has the ignoreCommand `echo "ignoreCommand on $VERCEL_GIT_COMMIT_REF at
$VERCEL_GIT_COMMIT_SHA ($VERCEL_ENV), as $(id -un)"; git diff --quiet HEAD^ HEAD -- src`. Each push is delivered as
GitHub sends it, signed with the stack's webhook secret by a few lines of Python that read it from
`$WEFT_E2E/webhook-secret`.

```sh
$W projects create skipper --repo acme/skipper
# push v1; commit README.md alone, push; commit src/page.html (v2), push; push branch docs/intro and deliver it twice
$W deployments list skipper; $W logs skipper; r skipper.weft.localhost /
$W deploy skipper --branch docs/intro
```

The first push built: its log shows the command, then "ignoreCommand on main at 4b3bfbd… (production), as nobody" and
"fatal: bad revision 'HEAD^'" (a first commit has no parent, so it builds, as on Vercel). The README-only push went
"skipped", with "skipped: `echo …; git diff --quiet HEAD^ HEAD -- src` exited 0: vercel.json's ignoreCommand skips this
deploy" under it; `skipper.weft.localhost` still answered "skipper v1", and the server kept the skipped deploy's build log
but not its checkout. The v2 push built and went live ("skipper v2"). `docs/intro` went "skipped" with "vercel.json's
git.deploymentEnabled turns off deploys of `docs/intro`", and delivered again answered `{"deployments":[]}`. The
README-only push delivered again after v2 did deploy (main's newest deploy was v2 by then, decision 0007), and its own
ignoreCommand skipped it, production staying on v2. `weft deploy skipper --branch docs/intro` ran no ignoreCommand and
was ready. The dashboard's deployments list shows each skipped one in grey with what skipped it and nothing to
promote, at 1280 and 390 px, with no sideways scroll. The checkout in the build container is the build user's
(`nobody`), so git trusted it even without the `safe.directory` it is given. Last run 4 December 2026.

## Last run

- Date: 2026-12-04
- Flow: Deploys the project's own rules skip: `acme/skipper`, whose vercel.json turns off `docs/*` and whose ignoreCommand is `git diff --quiet HEAD^ HEAD -- src`, pushed through signed webhooks: its first commit built (no `HEAD^`), a README-only commit skipped with production left on v1, a change to `src` built and went live, a push of `docs/intro` skipped by `git.deploymentEnabled` and deploying nothing when delivered again, and `docs/intro` deployed by hand built; the CLI and the dashboard (desktop and phone) saying what skipped each
- Result: Pass (decision 0068)
