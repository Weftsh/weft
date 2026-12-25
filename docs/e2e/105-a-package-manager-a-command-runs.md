# 105. A package manager a command runs

The conformance corpus found four monorepo app folders failing with "sh: 1: pnpm: not found": each one's `vercel.json`
runs pnpm, but the folder, deployed on its own, has neither pnpm's lockfile (at the repository's root) nor
`packageManager`, so Weft gave it npm alone. Vercel's build image has every manager. The manager a deploy's commands run
first is now provided at its latest (decision 0090). acme/monoapp has a `package.json` naming no manager and a
`vercel.json` whose install and build commands run pnpm; its build writes the user agent it ran under.

```sh
$W projects create monoapp --repo acme/monoapp && $W deploy monoapp && ready monoapp
$W deployments list monoapp | grep 'runs on'   # runs on Node 26.14.0 with pnpm 12.26.0
$W logs monoapp | grep -E 'pnpm|Done in'       # pnpm 12.26.0, kept on this server; $ pnpm install; Done in 28ms using pnpm v12.26.0
r monoapp.weft.localhost /                      # built with pnpm/12.26.0 npm/? node/? linux x64
```

Last run 8 December 2026, with pnpm 12.26.0 already kept on srv_a by flow 104.

## Last run

- Date: 2026-12-08
- Flow: A package manager a command runs (decision 0090): acme/monoapp, with no lockfile and no `packageManager`, its `vercel.json` running `pnpm install` and `pnpm run build`, built in runc on pnpm 12.26.0, the registry's latest; the page it built says pnpm/12.26.0 ran it
- Result: Pass
