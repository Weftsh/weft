# 0133: Servers made for Vercel run from the file that imports their framework, through a host of Weft's

Date: 2026-12-08. Status: accepted.

## Question

Vercel deploys an Express, Hono, Fastify, Koa, H3, Elysia or NestJS server with no configuration and no `start`
script: it finds the file that imports the framework and runs what that file exports, or what it starts listening.
The conformance corpus (decision 0131) deployed none of Vercel's examples of them: with no `start` script Weft
detected a plain Node project, built nothing to serve and answered 404 at the root. A server with a `server.js` and
no `start` script (Vercel's "node" preset) went the same way. How does Weft find these servers and run them as Vercel
does, on a server that runs a long-lived process rather than functions?

## Decision

- **Detection follows Vercel's presets** (`@vercel/frameworks` 3.35.1, read from the npm package, never run). A
  repository whose `package.json` depends on one of the frameworks, and that has an entry file importing it, is that
  framework: the entry is the first of `app`, `index`, `server`, `src/index`, `src/app`, `src/server` (for NestJS,
  `@nestjs/core`, first `src/main` and `main`), each with `.cjs`, `.js`, `.mjs`, `.mts`, `.ts` or `.cts`, whose text
  imports it as Vercel's pattern reads an import (`from`, `require` or `import`, then the quoted name). NestJS comes
  before Express and Fastify, which it runs on. They come after the frameworks that build a site (Next.js, Vite and
  the rest), as in Vercel's list, so a Vite front end with an Express dependency stays a Vite site.
- **A `start` script wins.** A repository that says how it starts (`"start": "node server.js"`) keeps the Node preset
  Weft already had, which runs that script: it is what the repository's own people run. Only a repository with no
  `start` script is run from its entry. With no entry and no start script, a framework named in `vercel.json` is a
  problem the deployment names, saying which files were looked for. A repository with no framework and a `server.*`
  or `src/server.*` file is Vercel's "node" preset, run from that file the same way.
- **The app is run by Weft's server host**, `node .weft/server-host.mjs <entry>`, a script of about 160 lines the
  agent writes into each such build (beside the Build Output API's function host, decision 0023). It imports the entry
  and serves on the port Weft gives the app whatever shape it has: a default export that is an Express, Koa or
  Fastify app, an `http.Server`, an object with a `fetch` (Hono, Elysia, H3 2), an H3 1 app or a plain request
  handler. An entry that starts listening itself, on 3000 or any port, is held to Weft's: the first `listen` goes to
  `PORT` on the loopback address, as Vercel's own host does. A TypeScript entry runs through Node's module hooks, with
  the repository's own `typescript` when it has one, else Node's type stripping. So no repository is edited and no
  framework is patched; a framework that moves on keeps working as long as it hands over its app in one of these ways.
- **The files in `public` are served before the app**, as Vercel's backends serve them (`getOutputDirName: "public"`):
  the preset sets the output directory to `public`, and the router answers from it first, passing the rest to the app,
  as it already does for any app with an output directory. (Until 8 December 2026 it did so only when the checkout
  had a `public` before the build, so a `public` the build wrote was not served, where Vercel serves it; with none at
  all, every request reaches the app.)
- **A host is never written through a link the repository left.** The agent writes both hosts as it puts caches back
  (decision 0106), refusing a link anywhere on the way: a repository whose `.weft`, or a folder above its root
  directory, is a link to somewhere else on the server fails its build, where before the function host was written
  wherever the link led.

## Consequences

- Vercel's server examples deploy with no edits, Express, Hono, Fastify, Koa, H3 and NestJS, each from a JavaScript or
  TypeScript entry, with its `public` files beside it. An entry that only listens and exports nothing works where
  Vercel's own host would.
- Elysia's `listen` needs Bun, which Weft does not yet run apps on: an Elysia entry that exports its app works, one
  that only calls `listen` fails with Elysia's own message until `bunVersion` is honoured (decision 0134 honours it).
- What `weft dev` runs is unchanged: the repository's dev script, as before.
