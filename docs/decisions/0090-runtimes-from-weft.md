# 0090: Runtimes come from Weft, by the version each repository asks for

Date: 2026-12-06. Status: accepted.

## Question

The PRD promises that customers deploy "without choosing runtimes, sizes or servers; we detect what the repo contains
and run each part the right way", for "static sites, Node/Bun HTTP servers, Next.js, Astro, React Router, SvelteKit".
Its builder row names Railpack and Nixpacks, which both provide the language runtime a repository asks for. Weft's
builds and apps run in containers that see the server's own programs (decisions 0047 and 0062), but the install
script, cloud-init and the self-host script install runc, buildah and git, and no Node. On a fresh server every
`npm install` fails with "npm: not found", and the first deploy of a server Weft made never builds. Where does an app's
runtime come from, and which version?

## Decision

- **The agent provides the runtime, per repository, as Railpack does.** A repository with a `package.json` builds and
  runs on a Node the agent fetched for it: the official Linux build from nodejs.org (`node-v<version>-linux-<x64|arm64>.tar.gz`),
  with npm and npx, which come with Node. A repository whose package manager is pnpm, Yarn or Bun gets that too, from the
  npm registry: the `pnpm` package, the `yarn` package (1.x, which hands over to a repository's own `yarnPath`), Yarn
  2 and later's `@yarnpkg/cli-dist` when `packageManager` names one, and Bun's own `@oven/bun-linux-<x64|aarch64>`
  packages, which hold its binary (`-baseline` on an x64 server whose processor lacks AVX2, which Bun's other build
  needs). Bun's projects get Node as well, since their packages' commands start with `#!/usr/bin/env node`.
  pnpm from 12 is a program built for each kind of server, in a package of its own (`@pnpm/exe.linux-<x64|arm64>`,
  glibc's) that the `pnpm` package lists among its optional dependencies. The `pnpm` package holds only placeholders:
  its install script, which Weft never runs, puts the program in their place, and without it they download the
  program into the package's own folder, which a build's container mounts read-only, so every such build failed. The
  agent fetches the program's package at the version the `pnpm` package names, checks it against the registry's
  integrity, unpacks it where the install script finds it (`node_modules/@pnpm/exe.linux-x64` in the `pnpm` package)
  and puts its program in place of each placeholder. A pnpm a server kept without its program is fetched again.
  (Added 8 December 2026, after the conformance corpus, decision 0131, found every build on pnpm 12 failing.)
- **A manager a command runs.** A repository that names no package manager (no `packageManager`, no lockfile of one)
  builds with npm, but a command it runs may call another: a monorepo's app folder, deployed on its own, often has a
  `vercel.json` whose `installCommand` is `pnpm install` while the lockfile stays at the repository's root. Vercel's
  build image has every manager, so it builds there. Here the manager the deploy's commands run first (its install,
  build, dev and release commands, its processes and its command crons, each step's first program) is provided too,
  at the registry's latest; what the repository names always wins. A script in `package.json` that calls one is not
  read. (Added 8 December 2026, after the conformance corpus found four such folders failing with "pnpm: not found".)
- **Which Node.** A project's own `node_version` (API, CLI `--node-version`, dashboard Build settings) when set, else
  `engines.node` in `package.json` (what Vercel reads), else `.nvmrc`, else `.node-version`: an npm version range
  (`20`, `20.x`, `^20.11`, `>=18 <23`, `18 || 20`), `lts/*`, `lts/<codename>`, or `node` for the newest. The newest
  LTS release that satisfies it is chosen, else the newest release that does; with nothing asked, **Node 22 LTS**
  (not whatever the newest LTS line is — Active LTS past 22 has removed APIs production apps still need). A range no
  release satisfies fails the build, saying so: "No Node release matches 15.99 (engines.node)".
- **Which package manager.** Detection's choice (decision 0011): `packageManager`, else the lockfile, else npm. Its
  version is the one `packageManager` names (Corepack's `pnpm@9.15.0`), else the registry's `latest`.
- **Which pnpm, by its lockfile.** A repository with a `pnpm-lock.yaml` and no `packageManager` builds on the newest
  release of the pnpm major its `lockfileVersion` asks for, as Vercel chooses it (`@vercel/build-utils`'
  `detectPnpmVersion`): 5.3 pnpm 6, 5.4 pnpm 7, 6.0 and 6.1 pnpm 8, 7.0 pnpm 9, and 9.0, which pnpm 9 to 12 all write,
  pnpm 10, Vercel's choice for every project made since 27 February 2025. The agent asks the registry for pnpm's
  dist-tag for that major (`latest-10`), which pnpm publishes for each; a mirror holds the same file
  (`registry/pnpm/latest-10`). A lockfile version Vercel does not read gets the latest. (Added 8 December 2026, after
  the conformance corpus, decision 0131, found 61 of its 96 folders failing on pnpm 12, which stops at build scripts
  nobody approved ("Run pnpm approve-builds") where pnpm 10 skips them with a warning, and two more on pnpm 12's
  lockfile policy.)
- **Checked before it is kept.** Node's archive against `SHASUMS256.txt` in the same release folder; a package against
  the `sha512` integrity the registry gives for that version, and against the hash a `packageManager` value carries
  (`pnpm@9.15.0+sha512.…`) when it has one. Each comes over HTTPS. A download that does not match fails the build and
  keeps nothing: "node-v22.11.0-linux-x64.tar.gz does not match SHASUMS256.txt from nodejs.org". The archive is unpacked
  following no link out of its own folder.
- **Kept on the server.** In the agent's data directory, under `toolchains/<tool>/<version>`, unpacked beside it and
  renamed into place, so a half-fetched one is never used and two builds asking for one version at once fetch it once.
  A later build that asks for it uses what is kept. One no build or running app has used for 30 days is removed.
- **Shown read-only, first on `PATH`.** Each build command and each app process sees the folders of its toolchain
  read-only, at the paths they have on the server, their `bin` first on its `PATH`; the server's own runtimes (on the
  agent's `PATH`, decision 0047) follow them, so a revision built before this still runs on the Node it was built with.
  The plain-process runtime puts the same folders first on `PATH`.
- **Recorded with the build.** The deployment's configuration says which exact versions its build ran on
  (`build.toolchain`), so its app, its one-off commands (`weft run`, decision 0083) and a rebuild on another server
  (decision 0036) run on the same, fetched there if that server lacks it. The deployment says it, beside what it runs
  (decision 0080): `runs on Node 22.11.0 with pnpm 9.15.0` in `weft deployments list`, and on its row in the
  dashboard. A build output's Node functions (decision 0023) run on the same Node.
- **A port, an adapter.** `Toolchains` provides a toolchain's folders, fetching it first if need be; its fake keeps
  toolchains in a folder of its own, and a contract suite holds both. `weft-adapter-toolchains` is the only crate that
  reads nodejs.org's release index and the npm registry. `WEFT_NODE_DIST` (default `https://nodejs.org/dist`) and
  `WEFT_NPM_REGISTRY` (default `https://registry.npmjs.org`) name a mirror; `file://` serves the feature tests' stand-in.
  `WEFT_NODE_DIST` set empty turns it off: builds use the server's own runtimes, as before, for a server that cannot
  reach either.
- **Nothing for an app with its own image.** An app built from a Dockerfile (decision 0077) runs in its image, with the
  runtime its image has. A repository with no `package.json` gets nothing.

## Why

- A runtime is the one thing every build needs and the server cannot be trusted to have. Asking people to install
  Node on their server, and the right version of it for each app, is choosing a runtime, which the PRD rules out.
- Installing one Node with the agent would pin every app on a server to it, and an app that needs Node 20 next to one
  on 22 could not share a server, which "one server holds many" needs.
- `engines.node` is what Vercel reads, so an app moving from Vercel builds on what it built on there. `.nvmrc` and
  `.node-version` are what developers already write for their own machines.
- Preferring LTS releases keeps `>=18` from landing on an odd-numbered release that leaves support in six months.
- The registry is where npm, pnpm and Yarn come from anyway; its integrity hashes are what `npm install` checks.
  Corepack, which did this before, has left Node's own releases from Node 25.
- Checking nodejs.org's sums over HTTPS is the trust a person installing Node by hand gives it. Checking the release
  keys' signatures on `SHASUMS256.txt.asc` would add a pinned list of keys to keep current; it is left for later.

## Consequences

- A server's first build of a Node version downloads it (about 50 MB) and its package manager; every later build uses
  what is kept. About 200 MB per Node version is kept on disk until 30 days unused.
- New settings: `WEFT_NODE_DIST` and `WEFT_NPM_REGISTRY` on the agent. The install script still installs no runtime.
- Builds and apps of a revision built before this keep running on the server's own runtimes, as they did.
- The PRD's builder row (Railpack) is met by Weft's own detection (decision 0011) and this; Python, Go and the rest
  stay "bring a Dockerfile", as the PRD's non-goals say.
