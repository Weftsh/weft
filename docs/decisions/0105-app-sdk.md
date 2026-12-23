# 0105: @weftsh/app, the SDK an app uses for its files and its jobs

Date: 2026-12-07. Status: accepted; the npm publish runs in the `release` environment since decision 0215.
The package was called `@weft/app` until 2026-12-22, and was never published under that name.

## Question

The PRD's storage table promises "Blob storage: blob API + SDK with signed URLs". Decision 0058 built the API, the CLI
and the MCP tools, and said "no SDK is needed, and the dashboard's TypeScript SDK has the operations". But `web/sdk`
is private, and is the dashboard's client: it calls with a browser's session and carries every operation's types. An
app's own code had two plain HTTP requests to write for each file, and nothing to check that a job's delivery is
Weft's. What does an app import, what does it hold, and how does it reach people?

## Decision

- **One small package, `@weftsh/app`, for what an app does with its own key**: its project's files (`blobs.put`, `get`,
  `url`, `list`, `delete`) and its background jobs (`jobs.enqueue`, and `jobs.isFromWeft(request)` in the route a job
  is POSTed to). These are the operations an app's key may call (decisions 0057 and 0058); everything else is a
  person's or an agent's, and is the CLI's, MCP's and the dashboard's. Its source is `web/app-sdk`.
- **It reads what every app already has.** `blobs` and `jobs` read `WEFT_TOKEN`, `WEFT_API_URL` and `WEFT_PROJECT`
  when called, never on import, so a build that imports the package and calls nothing needs none of them, and a
  missing one is named in the error. `weft({ token, apiUrl, project, fetch })` sets any of them by hand: another
  project, or a script outside Weft with a person's or an agent's token, for what that token may do.
- **The bytes go straight to the bucket, as decision 0058 says**: `put` asks the API for an upload URL, then `PUT`s the
  body to it with nothing else; `get` does the same with a URL that lasts a minute. The request to the bucket never
  carries the key (a test holds that). A body is text, bytes or a `Blob`: S3 needs a `PUT`'s length before it starts,
  so a stream of unknown length is not taken. `get` answers the bucket's `Response`, to read whole or stream, or
  `null` when there is no file.
- **Errors say why without leaking.** A refusal throws `WeftError` with the status, the API's code and its words. A
  bucket's refusal is named by its status and S3's error code alone: S3's answer can quote the request it refused.
  Neither the key nor a signed URL is ever in a message.
- **`isFromWeft` compares the delivery's `authorization` with `Bearer <WEFT_TOKEN>` to the end however early they
  differ**, from the web's `Request` or anything with Node's `headers` object. A job's delivery carries the app's key
  (decision 0057), which no visitor has.
- **No dependencies, no build step to run it.** The package is plain ESM (`.mjs`) with its types in JSDoc, checked by
  `tsc` and emitted as `.d.mts` when it is packed, so it runs as it is on Node 18 or later, Bun and Deno, and in the
  features test. It uses `fetch`, and the global `crypto` for idempotency keys where there is one (Node's where there
  is not, Node 18).
- **Held to the contract.** Its routes are written as `web/sdk/src/operations.ts` writes them, which a test of the
  contract holds to `weft_contracts::OPERATIONS`; a test of the package holds each of its routes to that list, so it
  cannot call a route the API lacks or send an input the operation does not name.
- **Its own gate, and its own scenarios.** `cargo xtask` runs its tests and types, and packs it to check what npm
  would get, when `web/app-sdk/` (or the generated list it is held to, or what every web package shares) changes:
  seconds, not the dashboard's browser suite. `specs/features/app-sdk.feature` runs an app built on it, as a real
  agent runs it, against the real control plane.
- **Published by the release workflow, under FSL like the rest.** Each release publishes `@weftsh/app` at the release's
  version, with npm's provenance, via **npm Trusted Publishing** (GitHub OIDC on `release.yml`, `id-token: write`,
  npm CLI ≥ 11.5.1). No long-lived `NPM_TOKEN`. The scope is our npm organization, `weftsh`: the scope `weft`
  exists on npm too and is not the one we publish to, so the package's gate refuses any other than `@weftsh`.
  Bootstrap once: npm wants the package to exist before a Trusted Publisher can be linked, so the maintainer
  first-publishes `@weftsh/app` by hand, then links repo `Weftsh/weft`, workflow `release.yml`, on npmjs.com (package
  Settings → Trusted Publisher, or `npm trust`). npm drops a link that publishes nothing within 2 days
  (<https://docs.npmjs.com/trusted-publishers>), so it is made right before a release. A misconfigured publisher or
  any other npm failure fails that job red; the GitHub release already stands. The licence is the repository's
  (FSL-1.1-ALv2): using it in an app is permitted use.

## Consequences

- An app keeps a file in one line and checks a job's delivery in one, with nothing to configure on Weft.
- `web/sdk` stays the dashboard's own; the two share the generated list of routes and nothing else.
- Per-preview blob stores and jobs queued from previews are still later (decisions 0057 and 0058): the package
  refuses nothing itself, and the API's refusal of a preview's key comes through as a `WeftError`.
- A wider licence for the package (MIT or Apache-2.0, so apps under any licence can bundle it without reading FSL) is
  the maintainer's call.
