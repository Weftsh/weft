# 0200: Inline edit, same-team copy, and split-channel encrypted export

Date: 2026-12-21. Status: accepted.

## Question

Decision 0006 seals every variable and lists names only; decision 0042 keeps values off the
dashboard. People still need to change a variable without retyping its name, reuse another project's
variables on the same team, and take a local `.env` without putting plaintext on the browser wire. How?

## Decision

- **Listings stay value-free.** `env.list` answers metadata only: name, environments, `updated_at`. It
  never carries plaintext. The dashboard never reveals or copies a value in the browser.
- **Inline edit.** The Variables tab's Edit pre-fills the name and environment scopes; an empty value
  keeps the sealed plaintext while scopes change. Values stay write-only on the page.
- **Copy within a team, server-side.** `env.copy_from` (`POST …/env/copy-from`) takes a source project on
  the **same team**, an environment, optional keys, overwrite and dry-run. Preview and result name keys
  and overwrite flags only — never values. The control plane opens sealed bytes and reseals under the
  target project's AAD. Another team's project as source or target is not found.
- **Split-channel encrypted export.** `env.export` (`POST …/env/export`) decrypts one environment in
  memory, formats a `.env`, encrypts it as OpenSSL `Salted__` AES-256-CBC with PBKDF2-HMAC-SHA256
  (600 000 iterations), and **emails** the ciphertext to a confirmed team alert address. The HTTP answer
  is only `{ key, decrypt_command, sent_to_masked_email, variable_count, filename }` — never the blob,
  never plaintext. The one-time passphrase is never stored, never logged, and never emailed. No mailer
  or no confirmed address is a clear 400/503. Export is rate-limited (twenty a minute per
  control plane) and audit-logged.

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
