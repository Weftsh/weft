# 107. An app in a folder of a workspace

The conformance corpus found a monorepo's app failing on npm (`solutions/testing/apps/main-site`): an app folder deployed
on its own has no lockfile or `packageManager` of its own, its workspace has them at its top, and Weft read only the
folder, so it ran `npm install`, which cannot install a `workspace:` dependency. The detector now reads each folder above
the app up to the repository's top, as Vercel reads a monorepo, and takes the first that names a manager. acme/workspace is
a pnpm workspace: its root `package.json` names `pnpm@12.26.0`, `apps/web` depends on `packages/greeting` through
`workspace:*`, and its build writes the user agent it ran under.

```sh
$W projects create workspace --repo acme/workspace --root-directory apps/web && $W deploy workspace && ready workspace
# before the fix: failed, "$ npm install", "npm error Unsupported URL Type "workspace:": workspace:*"
$W deployments list workspace | grep 'runs'   # runs: a web process, `pnpm run start`; runs on Node 26.14.0 with pnpm 12.26.0
$W logs workspace | grep -E 'pnpm|Done in'    # pnpm 12.26.0, kept on this server; $ pnpm install; Done in 43ms using pnpm v12.26.0
r workspace.weft.localhost /                   # hello from a workspace package; built with pnpm/12.26.0 npm/? node/? linux x64
```

Last run 8 December 2026: the first deploy with the agent before the fix, the second with it.

## Last run

- Date: 2026-12-08
- Flow: An app in a folder of a workspace (decision 0090): acme/workspace, a pnpm workspace whose root `package.json` names pnpm 12.26.0 and whose `apps/web` depends on `@acme/greeting` through `workspace:*`, deployed with `--root-directory apps/web`. Before the fix it failed on `npm install` ("Unsupported URL Type workspace:"); after, it built with `pnpm install` on pnpm 12.26.0 and serves the workspace package's greeting
- Result: Pass, after a fix
