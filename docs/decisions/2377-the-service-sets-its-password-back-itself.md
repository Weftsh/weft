# 2377: A service's Postgres sets the password its projects share back by itself

Date: 2026-12-30. Status: accepted. Adds to 0214 and 2050.

## Question

All projects linked to a Postgres sign in as `weft`, and Postgres lets a role change its own password or take it away. One
linked app that does locks every other out, and only the first start wrote the password. Who sets it back, and when?

## Decision

**The service does, at each start and within a minute of a change.** `start.sh` starts `keep-password.sh` beside Postgres. It
looks every 30 seconds, as the superuser on the container's own socket, and writes the password of `DATABASE_URL` where
Postgres keeps another, or none.

- **Not at a start alone**: no operation restarts a service, so a team would stay locked out. **Not at an unlink or on
  request**: each needs a new way to the server, and somebody who knows what happened.
- **Not a role for each project**: every table then has an owner of its own, which is another product.
- **It writes only where something changed.** Postgres keeps no password but what is made of it with a random salt, so the
  loop remembers what Postgres kept when it wrote, and compares. It reads that in the transaction that writes: read after
  it, a change the app made in between would be taken for its own, and stay. It forgets at a start, and so writes at each.
- **Not a sign-in to see whether it works**: the app has other ways to refuse one (#2379), and could take every connection.
- **A try waits 10 seconds at most** for a transaction the app left open, and the next look tries again. With the 30 between
  two looks that is within a minute of the end of that transaction, which an unlink brings.
- **It never ends with an error.** Postgres is its parent, and takes a child that does for a crash of its own: it ends
  every session and repairs itself.
- **It tells Postgres not to log the statement of an error**, which would put the password in the service's log.

## How it is kept

`specs/tla/ServicePassword.tla`; `crates/adapters/postgres/src/tests_marketplace_password.rs`, which runs `start.sh` on a real
Postgres.

## What this leaves

- An app that is still linked can change the password again and again. Unlink it.
- The other ways an app can leave its database shut to the others: #2379.
- Where the shell cannot start one more program (no memory left, say), it gives up quietly, and the password is next set
  back at the next start. Killed from outside, it takes the sessions with it, as any process of Postgres does.
