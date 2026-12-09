# 0134: A server made for Vercel runs on Bun where it asks to, with Bun fetched beside its package manager

Date: 2026-12-08. Status: accepted.

## Question

`vercel.json`'s `bunVersion` (`"1.x"`) runs a project's functions on Bun instead of Node, and so does `engines.bun` in
`package.json`. Weft read neither: `bunVersion` was "not supported; ignored", and every app ran on Node. Vercel's
examples made for Bun (`express-bun`, `hono-bun`, `nitro-bun`, `elysia`) answered 404 at the root in the conformance
corpus (decision 0131), and an Elysia server that only calls `listen` cannot start at all on Node: Elysia's `listen`
is `Bun.serve`. When does an app run on Bun on Weft, which Bun, and where does it come from?

## Decision

- **Which runtime, as Vercel chooses it** (`getNodeVersion` in `@vercel/build-utils`, read from the npm package, never
  run). `engines.bun` alone, or `bunVersion` alone, runs the app on Bun. `engines.node` with only `bunVersion` keeps it
  on Node, with a warning on `bunVersion`. `engines` naming both runs Node unless `bunVersion` is set too, with a
  warning on `engines.bun` that says so. Either value must be an npm range that allows a release of Bun 1 (`1.x`,
  `^1.2`, `>=1`), as Vercel's `getSupportedBunVersion` requires: `bunVersion` that does not stops the deploy with the
  key's name; `engines.bun` that does not is a warning, and the app runs on Node.
- **Which Bun: the newest.** Vercel runs any accepted range on its `bun1.x` runtime, the newest Bun 1 it has. Weft
  takes the npm registry's `latest` of Bun's platform package (`@oven/bun-linux-x64`, or its `-baseline` and `aarch64`
  kin), checked against the registry's integrity as every package manager Weft fetches is (decision 0090), and kept on
  the server. Bun publishes no dist-tag per major, so a Bun 2 on the registry would be taken: Weft will hold the major
  then, when there is one to hold. The build keeps what it ran on (`Node 26.14.0 with npm and Bun 1.4.5`), and a
  rebuild on another server asks for exactly that Bun again.
- **What runs on Bun: a server made for Vercel** (decision 0133). Its web process starts Weft's server host with `bun`
  in place of `node` (`bun .weft/server-host.mjs src/index.ts`); the host is the same script, and works under Bun as
  it does under Node, for an app it serves and for one that listens itself. Installing and building stay with the
  repository's package manager, as on Vercel, so an npm project asking for Bun installs with npm and runs on Bun,
  which is fetched beside npm; a project whose package manager is Bun already has Bun's program and fetches nothing
  more.
- **And the server Nitro builds.** Nitro's own Vercel preset (`nitropack` 2, `nitro` 3, read from the npm packages,
  never run) runs its function on Bun when `bunVersion` or `engines.bun` asks, and Nuxt builds through it. Weft builds
  a Nitro app (Nitro's preset, or Nuxt's) for Node, `.output/server/index.mjs`, which is Nitro's own server; it starts
  with `bun` in place of `node` the same way (`bun .output/server/index.mjs`), and only when the web process is
  exactly that command.
- **Anything else keeps its own command, and says so.** A Next.js app, a `start` script, or files served from an
  output directory run as they did, on Node, with a warning on the key that asked for Bun naming what still runs as it
  is written. On Vercel those run their functions on Bun; on Weft a framework's own server (`next start`) is the
  framework's program, and rewriting it to run under Bun would run something its authors did not ship.
  A project's functions in `api/` run on Bun too, once they are found (decision 0159).

## Consequences

- A server made for Vercel, a Nitro app or a Nuxt app that asks for Bun runs on Bun with no edits, and an Elysia server that only calls `listen`
  serves on the port Weft gives it (e2e flow 110). Whether Vercel's own Bun examples now serve is for the conformance
  corpus's next run to say.
- A toolchain carries Bun beside its package manager: the agent's claim, the wire's `ToolchainShape` (`bun`) and the
  dashboard's running line ("with npm and Bun 1.4.5") show it, and the server keeps Bun until nothing has used it for
  a while, as it keeps every package manager.
- `platform.json` takes `bunVersion` as `vercel.json` does.
- A Build Output API function asking for Bun (`runtime: "bun1.x"` in its `.vc-config.json`) still runs on Node through
  the function host (decision 0023), and the deployment carries a warning on that function that says so. The build
  output is read only once the build has run, after its toolchain was chosen, so running it on Bun is work of its own.
