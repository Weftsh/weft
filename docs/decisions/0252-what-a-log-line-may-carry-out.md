# 0252: What a line of the control plane's log may carry out of the server

Date: 2026-12-23. Status: accepted. Extends 0028.

## Question

An operator is to follow an error in PostHog to the control plane's own log lines (decision 0028 sends events, and no
text). Those lines are written on a server that holds every team's credentials, and an error's text can quote whatever it
failed on: a variable's value, a customer's domain, an email. What of a line may leave, and who decides it?

## Decision

One pure function decides, `LogLine::leaving` in `crates/domain/src/log_line.rs`. What it answers, a `LeavingLine`, is made
nowhere else, so what sends lines cannot be handed one that was not cleaned. Nothing sends any yet.

- **A field leaves only when it is on the list**: `request_id`, `method`, `route`, `status`, `code`, `id`, `kind`,
  `project`, `revision`, `deployment`, `server`, `team`, `webhook`, `delivery`, `event`, `attempt`, `attempts`, `outcome`,
  `seconds`, `bytes`, `rows`, `left_out`, `version`, `loop` and `error`. A filter alone could not do it: no filter knows
  every variable's value by sight. A new field stays on the server until someone puts it on the list.
- **`reason` and `why` never leave.** They hold what a build, an app or an agent said, which is the team's own output
  (decision 0172). `host`, `domain`, `login`, `name`, `repo`, `branch` and `path` do not either: they say whose line it is.
- **The message, `error` and every other field of text are cleaned**, in this order:

  | What | Becomes |
  | --- | --- |
  | Anything in double quotes, single quotes or backticks | `[quoted]` |
  | A URL, to the next space | `[url]` |
  | An email address, and anything else with an `@` in it | `[email]` |
  | A key: by how it starts (Weft's own, GitHub's, PostHog's, Stripe's, DigitalOcean's, AWS's, a JWT), after `Bearer`, as the value of a cookie or setting of Weft's, or 32 characters or more of hexadecimal or base64 | `[token]` |
  | An IP address, with its port | `[address]` |
  | A host's name | `[host]` |

- **In doubt, more is replaced.** `main.rs` becomes `[host]`, a long path `[token]`. An apostrophe opens no quote. A quote
  that does not close on its line hides the rest of that line. When a later line has a mark that could close it, all up to
  the end of the last such line goes, because which mark opens and which closes cannot be told. So does the rest of a line
  after a quote with an escaped mark in it.
- **What follows `Bearer`, the value of a cookie or setting, a URL and an email are looked for in the same text**, and
  those that overlap go as one. One after the other, an email in a query (`?as=ada%40example.com&auth=Bearer …`) takes
  the word `Bearer` away with it, and the token after it stays.
- **Marks percent-encoded once are read**: each rule reads a text as typed and as decoded, and what either finds goes.
- **One of Weft's own ids leaves as it is** in a field that holds ids. In a message it may be replaced.
- **Cleaned until nothing changes.** What comes out is what another cleaning would leave alone, the cut at 1,000
  characters included. So nothing the rules know can be left in it by the order they run in. A text that still changes
  after eight more rounds leaves as `[quoted]` alone.
- **The module and the release are `&'static str`**: words of the program, which cannot hold what it read as it ran.

## What is left of the risk

- A short value that is not in quotes and looks like a plain word passes inside an error's text: `password is hunter2`.
  This is why sending is off by default. It also passes in quotes that follow a letter, as in SQL's `E'hunter2'`: that mark
  is read as an apostrophe.
- Text encoded twice (`%253A`), or escaped as in HTML or JSON.
- A team's id can hold its GitHub login (`team_gh_…`, decision 0041), and leaves in `team`.
- The list is only as good as what is written in its fields. A line that puts an app's output in `error` sends it, cleaned
  as above and no more.
