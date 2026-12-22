# 0119: Semgrep with rules of our own on every run, over the files a change touches

Date: 2026-12-07. Status: accepted.

## Question

The PRD's testing strategy lists the security suite as "cargo-deny, cargo-audit, Semgrep, ZAP, pentest", static on
every pull request and a pentest before general availability. cargo-deny ran when a manifest changed; nothing else
did. Which static checks run, on what, and with which rules?

## Decision

- **Semgrep OSS, offline, with Weft's own rules in `.semgrep/`.** No registry rules, no account, no metrics
  (`--metrics=off --disable-version-check`): the public rule packs flag a great deal of what is fine here and miss
  what matters to Weft, while a rule of our own says what to do instead in Weft's own words. Each rule has a fixture
  beside it (`ruleid:` lines it must flag, `ok:` lines it must not), checked by `semgrep --test`. The rules:
  - **secret-in-derived-debug**: a struct that derives `Debug` and holds a field named like a token, secret,
    password or key. One `{:?}` in a log line, an error or a failed assertion prints it.
  - **blocking-call-in-async**: `std::fs`, `std::thread::sleep`, `std::process::Command`, `std::net::TcpStream` or
    ureq inside an async function or block, outside `spawn_blocking` and threads of their own. It holds up the Tokio
    worker and every task behind it.
  - **tls-verification-off**: accepting any certificate or host name, rustls's `dangerous()` configuration, or a
    `ServerCertVerifier` of our own.
  - **shell-script-built-from-values**: a value formatted into an `sh -c` script, where it runs as shell.
  - **sql-built-at-run-time**: `AssertSqlSafe` around anything but a literal.
  - **world-writable-mode**: a file mode that lets every user write, on servers where apps and builds run as other
    users.
  - **random-not-from-the-os**: a seeded or thread-local generator where tokens, keys and ids need the operating
    system's randomness.
  - **secret-compared-with-eq**: a token, secret, signature or MAC compared with `==`, whose time says how much of a
    guess was right.
  - **workflow-expression-in-run**: `${{ github.event... }}`, `github.head_ref` or an input written into a
    workflow's `run:` script, where a pull request's title or a branch's name becomes a command.
  - **html-from-a-string** and **astro-set-html**: `innerHTML`, `dangerouslySetInnerHTML`, `eval` and their kin in
    the web packages, and Astro's `set:html`.
  - **page-a-visitor-came-from** (22 December 2026): `document.referrer` read anywhere but through weft.sh's `cameFrom`,
    which keeps the site a visitor came from and not the page (decision 0028).
- **What it reads.** Rust, the web packages' TypeScript, JavaScript and Astro, and GitHub's workflows, minus what
  `.semgrepignore` leaves out: tests, stand-ins, fakes, test helpers and tools that never run on a server (xtask,
  the load client, fuzz targets) and the rules' own fixtures.
- **An exception says why, where it is.** A finding that is right to keep carries `nosemgrep: <rule> -- <why>` on
  the line before it, as eight do: the shell lines that are the project's own build, dev and app commands, the
  open-files limit formatted as a number, the migrations compiled into the binary, the control plane's check that two
  of the operator's settings differ, and the site's own Markdown and font faces.
- **Every run, on the files a change touches.** `cargo xtask affected` and CI's `cargo xtask ci` read each changed
  file Semgrep reads, named as `--include`s of a scan of the whole tree, since Semgrep reads a file named as a target
  even where `.semgrepignore` leaves it out. A change to the rules, `.semgrepignore` or the pinned release tests the
  rules against their fixtures and reads every file; so do `cargo xtask gates` and `cargo xtask semgrep`. Any finding
  fails the gate. On a developer's machine the gate takes Semgrep from `PATH` or else from `~/.cache/weft-semgrep`,
  where CI keeps it (a shell without that folder on `PATH` once skipped the gate and left CI to find what it would
  have); with neither, it is skipped, loudly, as other gates are.
- **Beside clippy and the tests.** The gate starts before clippy and is waited for after the tests: a few seconds of
  one processor, against minutes of compiling and testing. In CI it first installs itself there, into
  `~/.cache/weft-semgrep`, a virtualenv cached by `.semgrep/requirements.txt` and the runner's Python. A run that
  changes how the gates run already takes about 585 of its 600 seconds (tests 168 s, the site 101 s, the dashboard
  222 s), so an install as a step of its own, 17 seconds here and more on a cold cache, would have pushed such a run
  past its limit.
- **One release, pinned.** `.semgrep/requirements.txt` names Semgrep and every package it installs at an exact
  version (wheels exist for every one of them on Python 3.12 and 3.14, the runners' Pythons). CI refuses nothing else
  because it installs nothing else; on a developer's machine another release is used with a note that its findings
  may differ.
- **cargo-audit is cargo-deny's advisories check.** Both read the RustSec advisory database; `cargo deny check`
  already denies a crate with an advisory or one yanked, on every run that changes a manifest, against the lockfile as
  it then is. An advisory published later against an unchanged lockfile is found on the next such change: finding it
  sooner needs a schedule, which waits for the maintainer's agreement (decision 0114). Until then the heavy suites'
  `advisories` job reads the lockfile against the database as it is the day it is started (`-f suites=advisories`);
  its first run on GitHub's runner (48291857752, 9 December 2026) found none.

## Why not

- **Semgrep's registry rules (`p/rust`, `p/default`, `p/github-actions`)**: they need the registry at run time,
  which the gates must not, and they flag every `unwrap` in a test and every `sh -c` without knowing why it is there.
  Where one of their rules fits Weft, it is written here in Weft's words.
- **Clippy lints of our own (dylint)**: they would see types, which Semgrep does not, but each lint is a crate built
  against a nightly compiler, and none would read TypeScript, Astro or workflows.
- **CodeQL**: a second job, minutes long, on GitHub's runners on every push; one job on one runner is the budget.

## Consequences

- Semgrep's first findings were fixed before it became a gate: six types that derived `Debug` while holding a secret
  (the agent's and the control plane's configs, the CLI's `--token`, an issued personal token, the install settings,
  an alert link's query), and three blocking calls in async code (the router's handover socket, the ACME account
  file) with the unused local-disk object store that did the same throughout.
- A new rule lands with its fixture, and with the code it finds fixed or excused, in the same commit.
- ZAP, the dynamic half of the suite, and the pentest before general availability are not this decision's.

## Changed 21 December 2026: ast-grep finds the derived `Debug` that Semgrep's rule cannot see

Semgrep's `secret-in-derived-debug` matches a struct whose derive is a list of plain names. It never sees a derive that
holds a path, as every wire type's does (`utoipa::ToSchema`), a field of an enum's variant, or a plural
(`tokens: BTreeMap<String, String>`), and eight types that hold a token or a variable's value passed under it. It stays,
and the Rust rule pack (decision 0130), which matches the syntax tree and runs before every commit, now holds the rest
in two rules: one of the same name, for text or bytes under a secret's name in any struct or variant that derives
`Debug`, and `variable-in-derived-debug`, for `value`, `values` and `key` in the variables' own wire types and commands,
names too common to look for elsewhere. The eight have a `Debug` of their own that leaves the secret out.

## Changed 22 December 2026: a secret whose field's name does not say so

Both rules go by a field's name, and the second read two files alone, so twelve types that hold a secret under another
name still derived `Debug`: what `weft dev` starts with, the links to a whole log and to a preview, where to send an
upload and a server's install script, all of which the CLI holds; and, on servers, the variables of a build, of the
commands it runs and of an app's process, and the app's key in a job's delivery. None was found printed anywhere. Each
has a `Debug` of its own now: a variable's name and not its value, and no link, script or key.

- `secret-by-another-name-in-derived-debug` (the Rust rule pack, decision 0130) holds the shapes a name does not give
  away: names with their values (`env`, `vars` or `variables` of text by text), a `url` in a type that says when it
  expires, and an install's `script`. A deploy file's own variables, which are in the repository, and an image's take an
  exception that says so.
- `variable-in-derived-debug` reads all of the CLI and a job's delivery too.
