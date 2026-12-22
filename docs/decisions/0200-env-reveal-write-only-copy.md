# 0200: Inline edit, same-team copy, and split-channel encrypted export

Date: 2026-12-21. Status: accepted.

## Question

Decision 0006 seals every variable and lists names only; decision 0042 keeps values off the
dashboard. People still need to change a variable without retyping its name, reuse another project's
variables on the same team, and take a local `.env` without putting plaintext on the browser wire. How?

## Decision

- **Listings stay value-free.** `env.list` answers metadata only: name, environments, `updated_at`. It
  never carries plaintext. The dashboard never reveals or copies a value in the browser.
- **Inline edit.** The Variables tab's Edit pre-fills the name and environment scopes; with an empty value each
  environment ticked keeps its own, and one unticked loses it (changed below). Values stay write-only on the page.
- **Copy within a team, server-side.** `env.copy_from` (`POST …/env/copy-from`) takes a source project on
  the **same team**, an environment, optional keys, overwrite and dry-run. Preview and result name keys
  and overwrite flags only — never values. The control plane opens sealed bytes and reseals under the
  target project's AAD. Another team's project as source or target is not found.
- **Split-channel encrypted export.** `env.export` (`POST …/env/export`) decrypts one environment in
  memory, formats a `.env`, encrypts it as OpenSSL `Salted__` AES-256-CBC with PBKDF2-HMAC-SHA256
  (600 000 iterations), and **emails** the ciphertext to a confirmed team alert address. The HTTP answer
  is only `{ key, decrypt_command, sent_to_masked_email, variable_count, filename }` — never the blob,
  never plaintext. The one-time passphrase is never stored, never logged, and never emailed. No mailer
  or no confirmed address is a clear 400/503. Export is rate-limited (twenty a minute for
  each team) and audit-logged.

## Why

- Edit and copy cover day-to-day changes without a browser plaintext channel.
- Export needs a second channel (email for ciphertext, HTTP for the one-time key) so a stolen session
  cookie alone does not yield both halves.

## What this leaves for later

- A personal verified email on the member, apart from team alert addresses.
- Attachments on `Mail` instead of a delimited base64 block in the plain-text body.

## Changed 21 December 2026: a `.env` file a shell can read

The mailed file and `weft env pull` each wrote values with a formatter of their own, whose quotes suited dotenv
libraries and not a shell: `source .env` ran a value's backticks and `$(...)`, and split one at `&`. Both now use
`weft_domain::dotenv_line`: a value of plain characters as it is, one with nothing special in it in double quotes, any
other in single quotes, and one with a single quote of its own in double quotes with what a shell reads escaped. A line
break stays a line break inside its quotes. A test hands generated values to `sh` and reads back the same.

## Changed 21 December 2026: whose value an edit keeps

An edit with no value took the first value the variable had, production's, and wrote it to every environment named. So
an edit that touched nothing replaced a preview's own value with production's; and since `env.set` for previews is open
to a token held to previews, one request had production's value copied to where that token may read it.

- **With no value given, each environment named keeps the one it has**, untouched (`unchanged` in the answer). One that
  has none takes the other's.
- **Production's value goes to a preview only by the hand of someone who reaches production** (`Caller::reach`): people
  and the operator do, a token held to previews is refused (`403`), a dry run too. A value opened from the store carries
  the environment it is for (`Opened` in `crates/application/src/env_edit.rs`) and is written for that one alone;
  `carried_to`, the one way to another, asks who wants it.
- **An environment unticked in the dashboard's Edit loses its value**, where it was left as it was and the page said
  otherwise. `env.set` takes it as an input of its own, `only` (`weft env set <project> KEY "" --environment production
  --only`), so a client that does not say it changes nothing it does not name. Taking production's away needs
  production's reach.
- **Only what changed is deployed again**: an environment that keeps its value is left running.
- **The environment is not part of what a value is sealed to** (`<project>/<name>`), so the database, not the seal, says
  which environment a row is for. Binding it would need every row sealed again before the old form could be refused;
  until then the old form would still open, and hold nothing. It can go with the next change that seals every row again.
- **Export is limited for each team**, twenty a minute, counted once nothing but the mail relay can refuse it, with ten
  teams' worth for the control plane behind it (`crate::quotas`). It was one count for every team, which any one of them
  could spend. In-app feedback and browser errors had the same, and are counted by person and by address. A `static`
  that counts is refused by the Rust rule pack (`count-for-everybody`).
- "A stolen session cookie alone does not yield both halves" is true since a session is no longer given `env.pull`
  (decision 0042).
