# 108. Which pnpm, by its lockfile

The conformance corpus found 61 of its 96 folders failing with pnpm 12's "Run pnpm approve-builds": they have a pnpm
lockfile and no `packageManager`, so Weft took the registry's latest pnpm, which stops at any dependency's build script
nobody approved, where Vercel takes the pnpm major the lockfile's version asks for (pnpm 10 for '9.0'), which skips such
scripts with a warning. acme/pnpmlock has a `pnpm-lock.yaml` written by pnpm 10.28.0 ('9.0'), no `packageManager`, and
esbuild 0.24.2, whose install script is one nobody approved; its build writes the user agent it ran under.

```sh
$W projects create pnpmlock --repo acme/pnpmlock && $W deploy pnpmlock && ready pnpmlock
# before the fix: failed, "pnpm 12.26.0, kept on this server", "Error: ERR_PNPM_IGNORED_BUILDS", "Ignored build scripts: esbuild@0.24.2"
$W deployments list pnpmlock | grep 'runs on'   # runs on Node 26.14.0 with pnpm 10.34.9
$W logs pnpmlock | grep -E 'pnpm 10|Ignored|Done in'   # pnpm 10.34.9, fetched from registry.npmjs.org; Ignored build scripts: esbuild@0.24.2.; Done in 991ms using pnpm v10.34.9
r pnpmlock.weft.localhost /                      # built with pnpm/10.34.9 npm/? node/v26.14.0 linux x64; esbuild 0.24.2
$W deploy workspace && ready workspace && $W deployments list workspace | grep 'runs on'   # packageManager wins: pnpm 12.26.0
```

Last run 8 December 2026: the first deploy with the agent before the fix, the second with it.

## Last run

- Date: 2026-12-08
- Flow: Which pnpm, by its lockfile (decision 0090): acme/pnpmlock, a `pnpm-lock.yaml` at '9.0' and no `packageManager`, depending on esbuild, whose install script nobody approved. Before the fix it took pnpm 12.26.0, the registry's latest, which stopped with `ERR_PNPM_IGNORED_BUILDS`; after, it fetched pnpm 10.34.9 by pnpm's `latest-10` dist-tag, which skipped the script with a warning, and the page it built says pnpm/10.34.9 ran it. acme/workspace, which names pnpm 12.26.0, still built on 12.26.0
- Result: Pass, after a fix
