# 0252: What a line of the control plane's log may carry out of the server

Date: 2026-12-23. Status: accepted. Extends 0028.

## Question

An operator is to follow an error in PostHog to the control plane's own log lines (decision 0028 sends no text). They are
written on a server that holds every team's credentials, and an error can quote what it failed on: a variable's value, a
customer's domain, an email. What of a line may leave, and who decides it?

## Decision

One pure function decides, `LogLine::leaving` in `crates/domain/src/log_line.rs`. What it answers, a `LeavingLine`, is made
nowhere else, so what sends lines gets none that was not cleaned. How they are sent is decision 0262.

- **A field leaves only when it is on the list**: `request_id`, `method`, `route`, `status`, `code`, `id`, `kind`,
  `project`, `revision`, `deployment`, `server`, `team`, `webhook`, `delivery`, `event`, `attempt`, `attempts`, `outcome`,
  `seconds`, `bytes`, `rows`, `left_out`, `loop` and `error`. No filter knows every variable's value by sight. A
  new field stays on the server until it is on the list.
- **`reason`, `why` and `version` never leave.** They hold what a build, an app or an agent said, which is the team's own
  output (decision 0172). `host`, `domain`, `login`, `name`, `repo`, `branch` and `path` do not either: they say whose line it
  is.
- **The message, `error` and every other field of text are cleaned**:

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
  the end of the last such line goes, as which mark opens and which closes cannot be told. So does the rest of a line
  after a quote with an escaped mark in it.
- **Every rule looks at the same text, before any has replaced a thing**, and what overlaps goes as one. Else a quote
  that a stray mark opens (`?size=12%22&WEFT_TOKEN=%22…`) takes the word away that tells of a token, and a long key the
  first number of an address after a `/`. A space in a quote ends no URL (`?q="a b"&key=…`).
- **Marks percent-encoded once are read**: each rule reads a text as typed and as decoded, and what either finds goes.
- **One of Weft's own ids leaves as it is** in a field of ids. In a message it may be replaced.
- **Cleaned until nothing changes.** What comes out is what another cleaning would leave alone, the cut at 1,000
  characters included. A text that still changes after eight more rounds leaves as `[quoted]` alone.
- **weft.sh sends its lines at `info`** to our PostHog project: what led to an error is said there, not at `warn` (the
  maintainer's choice, 2026-12-22). By default none are sent.
- **The module and the release are `&'static str`**: words of the program, which cannot hold what it read as it ran.

## What is left of the risk

- A short value that is not in quotes and looks like a plain word passes inside an error's text: `password is hunter2`.
  So sending is off by default. It also passes in quotes that follow a letter, as in SQL's `E'hunter2'`: that mark
  is read as an apostrophe.
- Text encoded twice (`%253A`), or escaped as in HTML or JSON.
- A team's id can hold its GitHub login (`team_gh_…`, decision 0041), and leaves in `team`.
- The list is only as good as its fields: an app's output put in `error` is sent, cleaned as above and no more.
