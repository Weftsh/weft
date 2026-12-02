# 0031: Idempotency keys: a write sent again happens once

Date: 2026-12-02. Status: accepted.

## Question

The PRD's "Agent-safe writes" asks for "idempotency keys on all writes". An agent whose tool call timed out,
or a script whose connection dropped, cannot tell whether its write happened; sending it again could deploy
twice or make a second token. How does a client send a write again safely, and what happens when two copies
arrive at once?

## Decision

- **Any API write may carry `Idempotency-Key`** (1 to 255 visible ASCII characters; a UUID is a good one).
  `weft --idempotency-key <key> …` sends it with a command's writes; every write's MCP tool takes an
  `idempotency_key` argument. Reads ignore it.
- **The first request with a key runs, and its answer is kept for a day**, sealed with the control plane's
  secret key (some answers carry a token shown once). The same request again (same method, path and body,
  compared by digest) gets that answer back with `Idempotent-Replayed: true`, and runs no code: it is not
  written to the activity log or counted again.
- **A request while the first is in flight is refused** (`409 conflict`, exit 6), and **another request
  under a used key is refused** (`400 invalid_input`, exit 3): a key names one request.
- **Keys are their caller's**: the operator's, a member's, or one agent token's. Two callers using the same
  key are two keys.
- **Taking a key is one atomic insert-if-absent** (Postgres `INSERT … ON CONFLICT DO NOTHING`), so of any
  number of copies arriving at once exactly one runs. `specs/tla/Idempotency.tla` holds that a key changes
  something at most once, that a replay is the answer of the run that did, and that a request under a used key
  never runs; checking for the key and then taking it, as two steps, breaks the first (its must-fail config).
- **An answer of the control plane's own failure (5xx) gives the key back**, so the retry runs: such a request
  is taken to have changed nothing. Every other answer, refusals included, is kept.
- **A request cut off by a crash keeps its key in flight until the day is out.** Giving the key back sooner
  (the model's second must-fail config) lets a retry write again when the crash came after the write. The
  refusal says to check what the request did and send it again with a new key.

## Why

- The header and the 409/replay behaviour are what Stripe and the IETF draft describe, so clients that already
  retry with keys work unchanged.
- The caller's identity in the key's scope means a leaked key alone opens nobody's answer, and a replay never
  shows one caller another's token.

## What this leaves for later

- Writes that are several steps (a revision, then its build job) can still stop half-way on a 5xx, as they
  could before; a retry then runs them again. Folding such steps into one transaction is each store's own
  work, not this layer's.
- The CLI does not retry by itself; a script that wants retries passes `--idempotency-key`.
