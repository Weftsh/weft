# 0130: Weft's Rust rule pack: ast-grep's rules beside clippy's settings, with the log-redaction lint

Date: 2026-12-08. Status: accepted.

## Question

The PRD: "Unslop rule packs run locally and in CI: the TS packs from the unsloplabs npm org, plus a Rust pack (clippy
config + ast-grep rules) published alongside", with `.unslop/` holding "clippy.toml, deny.toml, ast-grep rules, TS rule
packs", and two rows of its gate table, "Unslop rule packs (Rust + TS), ast-grep rules" and "Secret scan, log redaction
lint", run before each commit and on every pull request. The TypeScript packs run since decision 0129, and the secret
scan in `cargo xtask check` from the first commit; `.unslop/` held clippy's and cargo-deny's settings, and no ast-grep
rule. Which rules does the Rust pack hold, how do they run, and where does a rule that is wrong for a line go?

## Decision

- **ast-grep 0.51.3, its project in `.unslop/sgconfig.yml`, its rules in `.unslop/ast-grep/rules`**, each with its cases
  (the code it must find and the code it must pass) in `.unslop/ast-grep/tests`. Two rules to start, each for something
  clippy cannot see and this repo has paid for:
  - `secret-in-log`, the **log-redaction lint**: a value named as a secret (`token`, `secret`, `password`, `private_key`,
    `api_key`, `secret_key`, `cookie`, `authorization`, `credential`, alone or at the end of a snake-case name) in what
    prints, logs or raises (`println!`, `eprintln!`, tracing's and log's macros and spans, `anyhow!`, `bail!`,
    `ensure!`, `panic!`), as an argument or inline in the format string. `format!` and `write!` are left alone: they
    build an `Authorization` header or an agent's settings file, which is where a token belongs. Test code (`*_tests.rs`,
    `tests/`, `#[cfg(test)]` modules, `#[test]` functions, the testkit and the features) is left out. What a derived
    `Debug` would print has rules of its own (Semgrep's, decision 0119, and since 21 December 2026 two here, below), and
    what reaches a build's or an app's log the agent's redaction at run time.
  - `lock-taken-twice`: a lock taken in the condition of an `if let`, a `while let` or a `match` and taken again on the
    same value inside its block, where the first guard still lives: the hang written down under "Known fixes".
  - `datagram-from-anyone-unfuzzed` (added 21 December 2026): a server that reads datagrams from anyone (`recv_from`) has
    a fuzz target that holds what it sends back, named where it reads (decision 0050).
  - `task-nobody-holds` (added 21 December 2026): no `tokio::spawn` or `std::thread::spawn` in the control plane or in an
    adapter, but for `loops::aside`, for work of a moment. What lasts as long as the process is one of its `Loops`, which
    ends the process when one of them ends; an adapter hands its loop back as a future (decisions 0043 and 0050).
  - `let-go-port-typescript`, `let-go-port-javascript` and `let-go-port-python` (added 24 December 2026), the first for
    another language than Rust: a port read off a listener that is then closed, which another program may take before it
    is used. In Rust `cargo xtask check` refuses it (`xtask/src/let_go_ports.rs`).
- **It runs with the static checks**, the whole tree each time (a third of a second for every Rust file), the rules
  tested against their cases first: `cargo xtask check`, the pre-commit hook and every CI run. CI installs the release
  `.unslop/requirements.txt` pins (the PyPI wheel `ast-grep-cli`, prebuilt) in a virtualenv it caches by that file, as
  it does Semgrep: 2 s on a cold cache. A developer's machine uses the `ast-grep` on its `PATH`, says when it is another
  release, and skips the pack loudly when there is none, as every gate whose tool is missing does.
- **A line a rule is wrong for takes `// ast-grep-ignore: <rule>` on the line before, with why.** None did at first: the
  whole tree passed both rules as it was.
- **The pre-commit hook also runs the web lint (ESLint, Prettier, Unslop's TypeScript packs) when the commit holds a
  file in `web/`**, beside clippy, so both rows of the PRD's table run before each commit.
- **The pack is published where the repo is**: `.unslop/` in this public repository, under its licence. Publishing it to
  the unsloplabs npm organisation beside the TypeScript packs is the maintainer's to do there; nothing here depends on
  where else it is published.

## Consequences

- Each rule was seen to fail with its pattern broken (its cases then report what they miss), and a planted
  `eprintln!("... {agent_token}")` fails `cargo xtask check`, naming the file, the line and this decision.
- Three more since 21 December 2026, for folders someone else wrote (`0221-folders-someone-else-wrote.md`):
  `folder-by-path`, `read-without-a-limit` and `proc-off-linux`, each seen to find the code it was written for.
- A new rule is a YAML file and its cases. `cargo xtask check` fails until every case holds, and until the tree passes
  it or says, line by line, why not.
  A rule that reads what stands next to something (`follows`, `precedes`, `nthChild`) skips comments, which ast-grep
  counts as neighbours, and one of its cases has a comment there.
- `.unslop/` is a global input (`xtask/src/affected.rs`): a change to a rule runs every Rust gate, as a change to
  clippy's settings does.

## Changed 21 December 2026: seven rules more

Each holds a hole a review found that day, has the code as it was among its cases, and found it in the tree before the
fix. The seven add less to a run than one run differs from the next.

- `secret-in-derived-debug` and `variable-in-derived-debug`: a type that derives `Debug` and holds a secret, or a
  project's variable (decision 0119, changed the same day, says what Semgrep's rule cannot see).
- For the CLI, which runs in folders and answers servers that may be someone else's (decisions 0033 and 0096, changed
  the same day): `cli-runs-git-plainly` (git is started in one place, told to run nothing the folder names),
  `cli-gives-a-program-variables` (only `weft dev` gives a program a project's variables, less those that steer it),
  `cli-writes-in-place` (a file is written beside its place and renamed over it, never through a link),
  `cli-reads-an-error-as-nothing` (a file that cannot be read is not one that is not there) and
  `cli-serves-one-at-a-time` (no connection waits on another that says nothing).

## Changed 27 December 2026: what a macro is given is read as code

To ast-grep, and to the parser under it, a macro's arguments are bare tokens: a rule on a call found it in
`let said = saved(..)` and passed it in `assert_eq!(saved(..), LOGGED)`. Eight rules had learned that one by one, each
with a branch of its own, and the reviews of #1517, #1607 and #1625 each found one that had not. So the Rust files are
read a second time with the macros written as the calls they look like, `assert_eq (saved(..), LOGGED)`, each letter
where it stood (`xtask/src/rule_pack_macros.rs`), and what a rule finds in there fails the gate as well.

- **A new rule needs no branch for macros.** Its cases are read as they are written, so a case with the call inside a
  macro does not hold without one, and is not needed: `rule_pack_macros_tests.rs` holds the reading for all of them.
- **Read**: the macros whose arguments are expressions (`assert!` and its kin, `format!`, `print!`, `write!`, `panic!`,
  `vec!`, `dbg!`, `join!`, `try_join!`, `anyhow!`, `bail!` and `tracing`'s levels), and what `matches!` looks at, without
  its pattern. **Not read**: `select!`, `json!` and Weft's own, which take more than expressions. A rule about one of
  those, or about a pattern or its `if`, still needs its branch.
- **The rest of the file stays as it is**, for a rule that needs something elsewhere in it: `clock-begun-by-hand` asks
  for `loop_places` anywhere in the file, and passed a `timeout` in `join!` while the functions without a macro were left
  out to save time (the review of #1661). It saved none that could be measured.
- **An `ast-grep-ignore` line does not work inside a macro**: the first reading finds nothing there and calls the line
  unused. What is meant is given a name with `let` before the macro, with the line before that.
