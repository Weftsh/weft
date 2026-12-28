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

## Changed 21 December 2026: what a key is held to, and for how long

- **The same request means the whole of it**: its method, its path with its query, and its body as it came. The query
  was left out, where a `DELETE` says all it takes, so `weft env unset ... --dry-run` answered under a key was replayed
  to the removal itself. A test sends each write the contract has under one key, then again with each of its inputs
  changed in turn, and none may be answered from the first.
- **A person's keys are kept apart by team too** (`IdempotencyScope`): the same key used on two teams by one person is
  two keys, where the second team's write was answered with the first's.
- **The request is kept as a keyed fingerprint** (HMAC-SHA256 under a key derived from the secret key), not a plain
  digest. A body may hold a variable's value or a password someone chose, and a digest of one is found by guessing by
  whoever has a copy of the database.
- **A day is a day for everybody.** Keys past it were forgotten only when their own caller used another; one that never
  came back left its answers, some with a token shown once, for good. A sweep every ten minutes takes them all, and the
  sessions that are over, which a browser that never signs out left the same way.
- **A failure gives the key back only when nothing was written.** Every 5xx did, where "such a request is taken to have
  changed nothing" was wrong of a write that was done and could not be read back for its answer: an agent that sent its
  rollback again, as the guide says it may, moved production back twice. Now:
  - What comes after a write no longer fails its answer: a deploy, a promotion, a rollback, a change of variables and a
    rotated key answer with what is known, leaving out what could not be read. The Rust rule pack refuses an
    answer that can fail after a handler's write (`fails-after-the-write`).
  - A handler makes the one write that must not be done twice inside `writing` (`bins/control-plane/src/writing.rs`): a
    deploy, a promotion or a rollback, a job, a one-off command, a server made or connected. A failure from there on (the
    store's reply lost, a cloud that did not answer) leaves the key in flight, and the retry is told `409`: see what it
    did, then send it again with a new key. A debug build stops on a handler of one of these that succeeds without it,
    and `specs/tla/Idempotency.tla` has the old rule as a version that must fail.
  - Every other write gives its key back on a 5xx as before, because asked again it finishes what it began (a variable's
    value, a server's install) or hands out what nobody received (a token, a link, an export).
- **Across the upgrade that brings this**, once: the same request sent again under a key answered before it is refused
  (`400`, use a new key), as a plain digest says nothing to the new check; a person's key is under a new name, so the
  same request runs again. Both last a day.

## Changed 22 December 2026: an answer that says to ask again later gives the key back

A write told that too many wait before it (`429`, decision 0087) has changed nothing, and its answer says when to send it
again. Kept under the key, that answer would be the retry's for a day. So a `429` gives the key back as a failure does,
where nothing was written.

## Changed 27 December 2026: taking a key is one statement, and one refused for a deadlock is run again

`take` deleted the caller's expired keys and then inserted the new one, so every write with a key waited for the database
once more than it had to. Now one statement does both: `INSERT … ON CONFLICT DO UPDATE`, which changes the row there only
where it has expired and clears its answer, and then the deletion of the caller's other expired keys. It is still the one
atomic step of `specs/tla/Idempotency.tla`.

The order matters. A statement has its own key first, and then deletes only the expired rows that no other request holds
(`FOR UPDATE SKIP LOCKED`). With a plain `DELETE` beside the insert, two requests of one caller that each took an expired
key and tidied up the other's waited for each other, and Postgres refused one of them (`deadlock detected`). What is
passed over goes with the caller's next key, or with the sweep.

Tidying up can still wait, though rarely: `SKIP LOCKED` does not cover an expired row that was updated since the statement
began. A `take` that waits for one holds its own key, so it and the sweep can wait for each other, and Postgres refuses
one of the two (SQLSTATE `40P01`). Nothing stands of a `take` that was refused, so it is run once more; refused again, the
write is answered as when the database cannot be reached, before it ran. A sweep refused instead waits for its next pass.
