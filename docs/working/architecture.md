# Architecture

Hexagonal, enforced by machines, so reviews can be about intent. `architecture.json` gives every crate a layer
and every layer what it may depend on; `cargo xtask check` reads `cargo metadata` and fails on any declared
dependency the file does not allow. Cargo refuses an undeclared dependency, so checking declarations is
checking the code. The pnpm workspace in `web/` is held to the same file: its `packages` section names each package, the
workspace packages it may use and the files outside its folder it may read, and the check reads every package.json and
import against it (decision 0127). `std` is always available, so the pure layers (domain, ports, application, contracts) also
list `forbiddenCode` (`std::fs`, `std::net`, `std::process`, `std::env`, `SystemTime::now`, `Instant::now`,
`thread::sleep`, `tokio::`, printing), which the check finds in their non-test code.

| Layer | May depend on | May not depend on |
| --- | --- | --- |
| `domain` | std, small pure crates (serde, thiserror) | tokio, any I/O crate, adapters |
| `ports` | `domain` | adapters |
| `application` | `domain`, `ports` | adapters, bins, vendor crates |
| `contracts` | `domain` | everything else |
| `reach` (`weft-reach`: HTTP clients that go by `SSL_CERT_FILE` too) | `ureq`, `rustls` | any crate of ours |
| `adapter` | `ports`, `domain`, `reach`, vendor crates | other adapters, bins |
| `fake` (`weft-adapter-fakes`) | `ports`, `domain`; any layer's tests may use it | vendor crates |
| `bin` | everything above, wired at the composition root | other bins |
| `ee` | public crates | nothing public may depend on `ee` |

- **Every vendor behind a port.** A port is a trait in `ports` with an in-memory fake in `adapters/fakes` and a
  contract suite in `testkit` that the fake and every real adapter pass unchanged. Vendor SDKs (the `vendors`
  list in `architecture.json`) may be imported only by adapters.
- **State machines are data.** Transition tables live in `domain`, mirrored 1:1 by the TLA+ specs, and a
  conformance test fails if the two differ. Enums and typestate make illegal states unrepresentable.
- **One contract, many surfaces.** Every operation is listed once in `weft_contracts::OPERATIONS` (id,
  route, inputs, CLI words, MCP tool). The control plane's and the CLI's parity tests fail if they lack one,
  so a UI-only or CLI-only action cannot land. `weft mcp` serves every operation as an MCP tool with no code
  per operation (its schema, method, path and body come from the contract). The TS SDK joins when the
  dashboard does. A new operation starts as an entry there, with a line in `weft_contracts::answers::ANSWERS`
  saying what it answers: the OpenAPI document (`docs/openapi.json`, served at `/v1/openapi.json`) is made from
  both, and every answer the control plane's tests and the features get is held to it, field by field.
- **Errors.** `thiserror` in libraries, `anyhow` only in bins. No `unwrap`, `expect`, `panic!`, `todo!`, or
  unchecked indexing outside tests: clippy denies them (`Cargo.toml` `[workspace.lints]`, `.unslop/clippy.toml`).
  `weft-testkit` alone lifts them, because it is test code and a broken contract must fail loudly.
- **No unsafe.** `unsafe_code` is forbidden workspace-wide; an exception needs a per-crate allow with a written
  safety note and the maintainer's agreement.
- **Idempotent, observable jobs.** Every job has an idempotency key, a `tracing` span and a telemetry event
  (decision 0172): the application reaches the job queue only through `Traced`, which the Rust rule pack holds.
- **Config is declarative.** `platform.json` per project, schema-validated; secrets only through the
  environment, never in code or in a committed file (the static checks scan for credential shapes).
- **Migrations expand, then contract** (decision 0112): a migration only widens what the release before it may do, and
  what narrows it (a drop, a rename, a new constraint) waits for a later one that says `-- contract: <release>`;
  a migration `main` has is never edited. `cargo xtask check` holds the first, the affected gates the second. A new one
  is a file in `crates/adapters/postgres/migrations` with the number of its issue, listed nowhere: `0317_words.sql`.
- **Small files, one job each.** Under 400 lines (`.rs`, `.ts`, `.tsx`, `.tla`, `.astro`, `.mjs`, and under `web/` every
  kind of JavaScript and TypeScript, counted as the web lint does), enforced. Split by responsibility before a file
  takes on a second job; tests for a large module go in a sibling `<module>_tests.rs` included with `#[path]`.

## Planned layout

Planned layout (PRD, "Repo layout"): `crates/` holds domain, application, ports, contracts, adapters (one crate
per vendor, plus `fakes`), frameworks, telemetry and testkit; `bins/` holds control-plane, agent, router and
cli; `web/` the pnpm workspace (the marketing site `web/site`, the dashboard `web/dashboard`, its controls `web/ui`, the API's TypeScript `web/sdk`, and `web/app-sdk`, `@weftsh/app`, the SDK apps import, published to npm); `ee/` hosted-only crates (none until ee/ has its own license: hosted billing and abuse controls are public crates under FSL, turned on by the operator's settings, decision 0087); `specs/tla` and
`specs/features`; `install/`, `skills/`, `docs/`. A crate is added to the workspace when it gets its first code,
never as an empty shell.
