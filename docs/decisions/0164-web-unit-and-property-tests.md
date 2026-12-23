# 0164: The web packages' tests run on Node's own runner, with fast-check for properties

Date: 2026-12-09. Status: accepted.

## Question

The PRD's testing strategy names, for the web: "Unit: cargo-nextest; Vitest for web" and "Property: proptest;
fast-check for web". The web packages (`web/sdk`, `web/ui`, `web/dashboard`, `web/app-sdk`) have had unit tests from
their first commit, on Node's own runner (`node --test`), and no property tests at all, where the Rust crates hold
their parsers and state machines to proptest. Which runner do the web packages use, and what is held by properties?

## Decision

- **Node's own runner, not Vitest.** Every web package's `test` script is `node --test`, which runs the TypeScript
  sources as they are (Node strips their types since 22.18, and `web/.node-version` pins 22.23.5) with
  `node:assert`. A unit test needs nothing installed, nothing configured and no bundler, and `@weftsh/app`, which apps
  install from npm, is tested on the Node it ships to (`engines`: 18 and later) with no runner of its own in its
  dependencies. Vitest would add Vite and its plugins to four packages for the same `test` and `assert` the runner
  has, with a configuration of its own for what TypeScript, the dashboard's Next build and Playwright already settle.
  What the PRD asks of the level, each module's logic tested beside it through its public interface, is what the web
  packages' tests do; the runner is the one difference, recorded here.
- **fast-check for properties, as the PRD says**, pinned (4.11.0) in the packages that hold them. The first are on
  what reaches the API from outside a page's own code: `request` in `web/sdk` (every route a page may call, with any
  text a person could type into it) and `call` in `@weftsh/app` (any project, key and inputs). A property reads the URL
  as a browser or Node's fetch reads it, with `new URL`, and holds that each input fills its own path segment, that
  the inputs a route does not name are never sent, that the rest go in a read's query or a write's body, and that an
  app's key is in its header and nowhere else. They run a thousand to two thousand cases each, in under a second, in
  the packages' ordinary `test` script, so every run that starts the web gates runs them.

## Consequences

- The first property found a hole on its first run. A path input of `.` or `..` was sent as it was, and a browser
  reads such a segment as a step up the path, escaped (`%2e`) or not: the dashboard's `servers.remove` of `..` would
  have gone to `POST /v1/remove`, and `@weftsh/app` with `WEFT_PROJECT=..` to `/v1/blobs`. No name the API gives is
  either, so `request` now refuses one (`invalid_input`) and `@weftsh/app` refuses such a project as unset
  (`not_configured`), before any request; a unit test in each tries it. The Rust clients encode `.` as `%2E` and send
  it through clients that do not resolve dot segments, and the control plane reads `%2E%2E` as a name, which no
  project, server or token has.
- A web module that turns outside input into something that matters (a URL, a header, a path) gets a property beside
  its unit tests, as a Rust parser gets a proptest.
