# 0135: Functions in `api/` run as Vercel runs them, and their source is never served

Date: 2026-12-08. Status: accepted.

## Question

A project made for Vercel keeps its server code as functions in `api/`, one file each: `api/hello.js` answers
`/api/hello`, `api/users/[id].ts` answers `/api/users/42`. Vercel finds them with no configuration (its builder
detection, `@vercel/fs-detectors`) and runs each with its runtime (`@vercel/node` for Node). Weft did neither. A site
with `api/` beside its pages was deployed as files, so `/api/hello` answered 404 and, worse, `/api/hello.js` answered
the function's source, which a person writing for Vercel never expects anyone to read and may hold what they would
never publish. Which files are functions, how are they called, what is never served, and what of `api/` does Weft not
run?

## Decision

- **Functions are found as Vercel finds them** (`detect-builders.js` in `@vercel/fs-detectors`, read from the npm
  package, never run). Every file under `api/` that a runtime claims is a function at its own path, its extension
  dropped: `.js`, `.mjs`, `.ts` and `.tsx` for Node, `.go`, `.py`, `.rb` and `.rs` for the others. A file in a folder,
  or with a name, that starts with `.` or `_`, anything under `node_modules`, a `.d.ts` file and a Go `_test.go` file
  are not functions. Two functions whose paths read the same once each dynamic segment stands for anything (`api/[a].js`
  and `api/[b].js`, or `api/user.js` and `api/user.ts`, or `api/user.js` beside any file named `api/user.json`, as
  Vercel compares against every file), and a path that names one dynamic segment twice, fail the deploy in Vercel's
  words. They are looked for before the build, in a checkout of at most 10,000 files under `api/`.
- **Routes as Vercel makes them.** After the deploy's redirects and its files, each function answers at its path, with
  the extension or without (`/api/hello.js` is `/api/hello`, not its source); then the deploy's rewrites, which may
  lead to a function, its parameters added to the query; then dynamic segments, more segments first, each segment's
  value added to the query by its name (`/api/users/42` gives `id=42`). Anything else under `/api` is 404, as it is on
  Vercel, not the site's own 404 page. A function sees the path and query the visitor asked for, as on Vercel.
- **Weft's function host runs them** (decision 0023), as the deploy's web process (`WEFT_API=.weft/api-functions.json
  exec node .weft/function-host.mjs`), on the Node the repository asks for (decision 0090). The agent writes beside the
  build which file each function is, and the host loads a function only from the file named for it, and only from
  inside the project, through no link that leads out. It calls it as `@vercel/node` calls it (read from the npm
  package, never run): a default export, through the `.default`s TypeScript and CommonJS leave, as `(req, res)` with
  Vercel's helpers (`req.query`, `req.cookies`, `req.body` read when asked for, a body sent as JSON that is not answered
  400 "Invalid JSON", and `res.status`, `res.send`, `res.json`, `res.redirect` as Vercel writes them), unless
  `NODEJS_HELPERS=0`; web-standard handlers, one per method (`GET`, `POST`) or `fetch`, with a `Request`; a function
  whose `config.runtime` is `edge` as an edge function; and a server the module starts, through its own handler. A
  TypeScript function is compiled with the project's own `typescript` where it has one, and otherwise run with Node's
  type stripping, as the server host does (decision 0133), through the same hooks. vercel.json's `functions` gives a
  function its `maxDuration`, held as a build output's is (decision 0067); a pattern that names no function is a
  warning. A function given Vercel's helpers is answered 413 for a body over Vercel's 4.5 MB, as the helpers read it
  whole.
- **What only the platform reads is never served.** Once a project has functions, nothing in `api/` is served as a file,
  nor `package.json`, the lockfiles, `node_modules`, `middleware.js` or `README.md`, as Vercel serves none of them. And
  for every deploy, before this one too, no file a runtime would claim as a function is served from a checkout, and
  `.weft`, where the agent writes its hosts, is never served (`never_served`).
- **What Weft does not run is named, and answers 404.** A Go, Python, Ruby or Rust function is a warning on the deploy
  naming its file and its language: the PRD leaves those runtimes out of the first version, and an app in any language
  runs from its Dockerfile. An app whose own server answers every request (a framework's, a Procfile's, a Dockerfile's,
  or one Weft starts for a server made for Vercel) keeps it, and `api/` is a warning saying its functions are not run.
  Remix, React Router, RedwoodJS, Storybook and the Node and Bun presets are left alone, as Vercel leaves them.
  `bunVersion` with functions in `api/` is a warning: they run on Node (until decision 0159).

## Consequences

- A site with functions in `api/` deploys with no edits and its functions answer (`specs/features/api-functions.feature`,
  e2e flow 112). Whether Vercel's own examples of them now deploy is for the conformance corpus's next run to say.
- A deploy that served a function's source before this release stops serving it at once, since the router refuses it
  for every deploy, without a new build.
- Functions in `api/` beside an app's own server, which Vercel runs side by side, were not run: that app has one web
  process. Beside a server made for Vercel they now run in its process (decision 0136).
- Changed 22 December 2026: what the functions of a project read of their requests is held to a part of the memory they
  share, helpers or not, and `platform.json` may say how much a request to one may carry (`maxBodySize`), which the helpers
  take in place of Vercel's 4.5 MB (decision 0233).
- Functions in `api/` asking for Bun ran on Node, as a build output's do (decision 0134); they run on Bun since decision
  0159.
