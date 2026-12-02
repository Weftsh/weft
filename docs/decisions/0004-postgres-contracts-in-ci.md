# 0004: The Postgres adapter's contracts run on a real Postgres in every affected CI run

Date: 2026-12-02. Status: accepted.

## Question

The testing rules keep vendors out of ordinary test runs: fakes every run, real vendors on demand. Postgres
is a vendor. Should `weft-adapter-postgres` wait for the on-demand job too?

## Decision

No. Its contract suites (the same ones the fakes pass) and its concurrency tests run against a real Postgres
whenever the crate is affected, locally and in CI. `cargo xtask` starts a throwaway server for that run only
(`xtask/src/postgres.rs`): a temporary directory, a free port on 127.0.0.1, durability off, stopped and
deleted when the run ends. It sets `WEFT_TEST_DATABASE_URL` for the tests and nothing else.

## Why

- The guarantees the TLA+ models need (an alias compare-and-set, one live lease per job, many servers
  claiming at once) are Postgres's row locks and transactions. A fake cannot show them; only Postgres can.
- It costs about two seconds: no network, no account, no secret. GitHub's Ubuntu runners ship the Postgres
  binaries, so CI installs nothing.
- It runs only when the adapter or something it depends on changed, like every other test.

## Consequences

- A laptop without Postgres skips that crate's tests and says so; CI never skips them.
- `WEFT_TEST_DATABASE_URL` set by hand points the tests at a server you run instead.
- S3, SSH and cloud APIs stay on demand: they need the network, accounts and secrets.
