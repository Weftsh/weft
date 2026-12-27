# 0252: What a line of the control plane's log may carry out of the server

Date: 2026-12-23. Status: accepted. Extends 0028.

## Question

An operator is to follow an error in PostHog to the control plane's own log lines (0028 sends no text). They are
written on a server that holds every team's credentials, and an error can quote what it failed on: a variable's value, a
customer's domain, an email. What of a line may leave, and who decides it?

## Decision

One pure function decides, `LogLine::leaving` in `crates/domain/src/log_line.rs`. What it answers, a `LeavingLine`, is made
nowhere else, so what sends lines gets none uncleaned. How they are sent: 0262.

- **A field leaves only when it is on the list**, `FIELDS` in that file: ids, numbers, fixed words and `error`. No filter
  knows every variable's value by sight.
- **`reason`, `why` and `version` never leave.** They hold what a build, an app or an agent said, the team's own
  output (0172). `host`, `domain`, `login`, `name`, `repo`, `branch` and `path` do not either: they say whose line it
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
  | A team's own id: `team_` and all of `a-z0-9_-` after it | `[team]` |

- **In doubt, more is replaced.** `main.rs` becomes `[host]`, a long path `[token]`. An apostrophe opens no quote. A quote
  that does not close on its line, or has an escaped mark in it, hides the rest of that line, and all up to the end of
  the last line with a mark that could close it.
- **Every rule looks at the same text, before any has replaced a thing**, and what overlaps goes as one. A space
  in a quote ends no URL.
- **Marks percent-encoded once are read**: each rule reads a text as typed, as decoded, and as decoded but for a
  `%5B` that takes the `B` of `Bearer`. What any finds goes.
- **One of Weft's own ids leaves as it is** in a field of ids, but never a team's, which can hold a GitHub login (0041):
  what sends the line puts the id of its events (0028) in `team`.
- **Cleaned until nothing changes**, the cut at 1,000 characters included. A text that still changes after eight more
  rounds leaves as `[quoted]` alone.
- **weft.sh sends its lines at `info`**, where what led to an error is said (the maintainer's choice, 2026-12-22). By
  default none are sent.
- **The control plane's own module and release are `&'static str`**: words of the program.
- **A server's line is cleaned the same, and its module and release are checked**: somebody sent them. Only
  `Origin::of_server` (`log_line/origin.rs`) makes one.
  - The module starts with a crate on its program's list, whole. After it come `::` and names as Rust has them, 200
    characters at most, and no key: by how it starts, or a name of 32 characters or more. Else no line is made.
  - The release is three numbers of at most five digits, with `-rc.` and such a number or not. Else it is `unknown`.

## What is left of the risk

- A short value that is not in quotes and looks like a plain word passes inside an error's text: `password is hunter2`.
  So sending is off by default. It also passes in quotes that follow a letter, as in SQL's `E'hunter2'`: that mark
  is read as an apostrophe.
- After the crate's name, the module of a server's line can hold a plain word, as a message can.
- Text encoded twice (`%253A`), or escaped as in HTML or JSON.
- The list is only as good as its fields: an app's output put in `error` is sent, cleaned as above and no more.
