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
  environment ticked keeps its own, and one unticked loses it, once confirmed (changed below). Values stay write-only
  on the page.
- **Copy within a team, server-side.** `env.copy_from` (`POST …/env/copy-from`) takes a source project on
  the **same team**, an environment, optional keys, overwrite and dry-run. Preview and result name keys
  and overwrite flags only — never values. The control plane opens sealed bytes and reseals under the
  target project's AAD. Another team's project as source or target is not found.
- **Split-channel encrypted export.** `env.export` (`POST …/env/export`) decrypts one environment in
  memory, formats a `.env`, encrypts it as OpenSSL `Salted__` AES-256-CBC with PBKDF2-HMAC-SHA256
  (600 000 iterations), and **emails** the ciphertext to a team alert address confirmed at least 12 hours
  ago (changed below). The HTTP answer is only
  `{ key, decrypt_command, sent_to_masked_email, variable_count, filename }` — never the blob,
  never plaintext. The one-time passphrase is never stored, never logged, and never emailed. No mailer
  or no such address is a clear 400/503. Export is rate-limited (twenty a minute for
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
libraries and not a shell: `source .env` ran what a value has in backticks, cut one short at an `&` and read `\n` for a
line break. Both now use `weft_domain::dotenv_line`, which writes a value

- of plain characters as it is; an `&` is no longer one of them;
- with none of `"`, `\`, `$` and a backtick in it, in double quotes;
- with one of those and no `$`, no `'` and no `\` at its end, in single quotes;
- of any other kind in double quotes, with a backslash before each of those four.

A line break stays a line break inside its quotes. A value with a `$` is never in single quotes: Next.js and Vite take
a line's quotes off, whichever they are, and then put a variable's value in for each `$` with no backslash before it,
which would leave most of a password hash out. No line suits every reader, so what each reads is:

- **A shell**, every value as it was set. A test hands generated values to `sh` and reads back the same.
- **Next.js and Vite**, each value of the first three kinds as it was set. Of the last kind, a `$` as it was set, but
  they keep the backslash before a `"`, a `\` or a backtick: the first two as before, the backtick because a shell would
  run it. A `\` with an `n` or an `r` after it, two characters of such a value, is read as a backslash and a line break,
  as before.
- **A dotenv library that puts no variables in**, the same, but the backslash before a `$` too, as before.
- **A reader that takes each line as it stands** (`docker run --env-file`), the quotes as part of the value, as before,
  now of one with an `&` too, and a value of several lines in pieces.

The dotenv libraries read a Windows line end inside a value as a plain one. (`@next/env` 16.5.0, Vite 8.4.1 and dotenv
17.4.2 were each given the lines before and after, 22 December 2026.)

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
- "A stolen session cookie alone does not yield both halves" takes two rules: a session is not given `env.pull`
  (decision 0042), and an export waits until its address is as old as a session can be (the next section).

## Changed 22 December 2026: an export waits until its address is as old as a session can be

An export went to any address the team had confirmed, and whoever holds a browser's session can name an address and
confirm it. So the mail was a second channel only while the address was somebody else's: an export could give a session
both halves.

- **An export is mailed only to an address confirmed at least 12 hours ago**, the length of a browser's session
  (`SESSION_LENGTH`; the rule is `export_address` in `crates/domain/src/alerts.rs`). A session is never made longer, so
  the one an address was named with has ended before that address is mailed anything. If a session's length changes, the
  wait changes with it.
- **It goes to the first of the team's addresses that is old enough**, also when a newer one stands before it. An
  address removed and named again counts from its new confirmation; naming a confirmed one again changes nothing.
- **The rule is the same for every caller**: a session, a member's token, an agent's and the operator's. A token that
  may export may read the same variables at once with `weft env pull`, so the wait takes nothing from it, and one rule
  leaves no caller to go round it by.
- **With none old enough it is refused** (`400`), before a value is opened, a mail sent or the team's twenty a minute
  counted. The refusal names the address that will be first, when that is, and `weft env pull`. The address is masked, as
  in the answer to an export: an agent's token may export and may not list the team's addresses.
- **Alerts do not wait.** They are mailed to an address from the moment it is confirmed: they carry no variable, and a
  team that has just named an address wants to hear of the next outage.

What it costs: a team that names its first address waits 12 hours for its first export. An address confirmed longer ago
works as before, since `confirmed_at` was stored already.

## Changed 23 December 2026: the rule for a browser's session, and what is accepted

**A browser's session is given no token that acts on the API, no key a server calls in with, and no variable's value.** A
session is a cookie. A script on a dashboard page, or whoever sits at a browser left signed in, can use it, so what a
session is given is what they can take away.

- **A token that acts on the API** is one that changes something or reads a variable's value. Letting an MCP client in to
  read stays one click for a session (decision 0241): its token does neither.
- **An encrypted export goes to an address confirmed for 12 hours or longer.** It is that long because a session lasts 12
  hours and is never made longer: the session that named an address has ended before that address is mailed anything.

Decision 0042, "what a session is given and refused, in one place", lists the operations and what needs a yes at GitHub.

The rule is about what Weft answers. Two ways round it are open, and both are accepted:

- **Whoever may deploy can have the app give its values away.** A session may deploy, and code that is deployed reads its
  environment's variables, the app's own key (`WEFT_TOKEN`) among them. So a session can deploy code that prints them or
  sends them somewhere.
- **Whoever may connect a server can read the variables there.** A session may connect a server or a cloud account to the
  team, and a server is given the variables of what it builds and runs. So whoever has root on a server they connected, or
  holds the cloud account, can read them on it. This is accepted as deploying is, for the same reason.

The reason: a trip to GitHub for each deploy, promote and server move would cost everybody more than it protects. These are
what people do all day, and a session that may do none of them is no use. What holds instead is that the activity log says
who did it and when, that another site cannot make a signed-in browser do either (decision 0042), and that a session ends
after 12 hours.

The log does not always say what it was done with:

- **A deploy** names the project, and not the branch or the commit.
- **A server connected** is not named by that entry. Once Weft installs it over SSH, the log has its id and its address.
- **A cloud account connected** is not named, nor its provider. A server made in one is told by the provider alone.

One test asks a session for everything it may ask for: `callers_session_tests.rs`, described in decision 0042. Another there
holds what the log says of these.

## Changed 27 December 2026: Edit asks before it takes a value away

"Save changes" took the value away from an environment that was unticked at once, and the value cannot be read back.
Decision 0042 asks before something is removed, whatever the button is called.

- **An edit that unticks an environment the variable had opens the dialog that "Remove" opens.** It names the environment
  that loses its value, opens its button once the variable's name is typed, and is left to a person by a browser agent.
  Nothing is sent before that. It asks too when a value is typed in the same edit, or the value moves to the other one.
- **Every other edit is saved at once**, as before, and so is a new variable.
- **`env.set` is unchanged**: `only` on the command line, in the API and in MCP is written out by whoever wants it.
