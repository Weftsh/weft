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
- **Before it writes, it ends every session of `weft` that came over the network.** An unlink cuts the app's connection off,
  and Postgres goes on with a statement whose client is gone: one that changed the password every two seconds, or held a
  transaction open around a long `SELECT`, kept the others out for good. The other projects' sessions end too, as nothing
  tells one project's from another's. They connect again, with the password that leads in by then, and a linked app could
  end them already, as each role may end its own sessions.
- **It ends none but for what an app did.** A restore signs in on the container's own socket, and no try is made meanwhile (2379). The first try
  after a start ends none either: the apps have just come back. Where an app holds the role's row, that try's statement
  fails and the next try ends the sessions. One whose connection is cut off, as by a Postgres that repairs itself, says
  nothing of an app, and the next one is as the first. `psql` tells the two apart by how it ends (3 and 2).
- **It begins once Postgres answers over the network.** The first start has a server of its own, on the container's socket
  alone, which is stopped at any moment.
- **A try waits 10 seconds at most** for a transaction that has the role's row, and the next look, 30 seconds on, tries again.
- **It never ends with an error.** Postgres is its parent, and takes a child that does for a crash of its own: it ends
  every session and repairs itself.
- **It tells Postgres not to log the statement of an error**, which would put the password in the service's log.

## How it is kept

`specs/tla/ServicePassword.tla`; `crates/adapters/postgres/src/tests_marketplace_password.rs`, which runs `start.sh` on a real
Postgres.

## What this leaves

- An app that is still linked can change the password again and again, and each time the others' sessions end. Unlink it.
- An app may leave a trigger, or a function in an index, that changes the password when another project writes to that table
  or Postgres reads it by itself. The service sets it back each time. Only taking it out of the database ends it, which any
  linked project can, as all own it.
- The other ways an app can leave its database shut to the others: decision 2379.
- Where the shell cannot start one more program (no memory left, say), it gives up quietly, and the password is next set
  back at the next start. Killed from outside, it takes the sessions with it, as any process of Postgres does.
