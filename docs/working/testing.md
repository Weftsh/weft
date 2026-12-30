# Testing standards

Each kind of test has one job. Prove a thing at the lowest level that can prove it.

| Level | What it proves | Where it lives | Runs |
| --- | --- | --- | --- |
| Formal | No interleaving breaks an invariant | `specs/tla`, checked by TLC | Every CI run (seconds) |
| Spec conformance | Code transition tables equal the model's | Tests in `domain` that read `specs/tla` | Every CI run |
| Unit | One module's logic | `#[cfg(test)]` beside the code | Every CI run |
| Property | Invariants over generated inputs (parsing, state machines, placement) | `proptest` beside the code | Every CI run |
| Snapshot | What the CLI prints and the API answers, word for word (insta, decision 0122) | `crates/features/src/snapshots.rs`, held in `src/snapshots/` | Every CI run that can affect them |
| Contract | Every adapter of a port behaves the same | Suites in `crates/testkit`, run once per adapter | Fakes and Postgres every affected run; other real vendors on demand |
| Behaviour | A user promise holds | `specs/features/*.feature`, steps in `crates/features` (cucumber-rs; Playwright for UI) | Every CI run that can affect them, against the real control plane and CLI with fakes behind them |
| Integration | SSH install → agent → build → route → freeze → wake on real VMs | The VM matrix, `tools/vm-test.sh` (decision 0124) | On demand, then before release |

- **Test through the public interface**: a crate's `lib.rs` exports, an HTTP route, the CLI.
- **No vendor in a test.** Use the fakes. Real S3, SSH and cloud APIs run only in the on-demand contract job.
  Postgres is the one exception (decision 0004): its adapter runs the same contracts on a throwaway local
  server, because the guarantees the models need are its locks.
- **Each dashboard call has a number of trips to the database** (`CALLS` in `bins/control-plane/src/http/database_trips_tests.rs`),
  counted on that Postgres. Above it: ask in fewer statements, or raise it and say why. Below it: lower it.
- **So does each call that writes** (`WRITES` in `database_trips_writes_tests.rs` beside it), a deploy, a promote and a server's
  calls about a job among them. An operation that writes has a row there, or a reason to need none in `NEED_NONE`.
- **So does one pass of each of the control plane's loops** (`LOOPS` in `database_trips_loops_tests.rs` beside it), for two
  teams of one project, two of fifty, and ten of one. The three are the same, or the row names the issue that mends it. A
  loop with no row is refused, unless `UNCOUNTED` says why it needs none.
- **And no pass reads more because its projects deployed more** (`database_trips_loops_history_tests.rs` beside it): every
  loop in `LOOPS`, with 400 old deployments a project and with 1,600. A statement that touches over twice the blocks is
  refused, unless `GROWS` names the open issue that mends it.
- **A new adapter passes the port's contract unchanged**: one line, `weft_testkit::object_store_contract!(make())`,
  generates a `#[test]` per case. If the contract must change, it changes for every
  adapter in the same commit.
- **A bug fix starts with a test that fails for the bug's reason.**
- **A test you write, rewrite or give more time is seen to fail with what it guards broken on purpose**: `git add` your work
  first, then take out the line, the cut to one team or the command it is there for, or put the limit past its bound, and run
  it. `git restore <file>` then takes back only the breakage; without the `git add`, all you had not committed in that file
  goes with it. One that stays green guards nothing, and every gate is green with it.
- **Name a test for what the thing does**, in plain words: `refuses_a_preview_for_someone_outside_the_org`.
- **Time and ids are injected** (a `Clock` port, an id generator). No sleeps; wait on a condition.
  The rule pack refuses a fixed one in a `*.test.ts` or `*.test.mjs` (`test-sleeps-a-fixed-time-typescript`, `-javascript`).
  In Rust it refuses a stand-in's `thread::sleep` and a `pg_sleep` that hold something while the test looks
  (`test-holds-for-a-fixed-time`): hold it until the test lets go.
- **A Rust test or a `weft-features` scenario you add or edit holds on a busy machine**: run `cargo xtask shake` before you
  push it, as CI does; `--scenario <file>:<line>` runs one scenario. One that fails there waits for a time; let it wait
  for what the code itself says, or hold the clock (`ManualClock`). A wider limit is no fix.
- **It holds in one process with the others you add or edit**: `cargo xtask shake` runs those of a test program so first,
  for 10 seconds at most where each run is short. nextest never does, `cargo test` always. Give each test a static, a
  folder and a port of its own, or let them take turns on a lock.
- **It holds when its thread is held up between two looks at the clock**: `cargo xtask shake` then runs each alone with the
  clock 0.7 seconds later from one of its looks at it on (`xtask/src/shake_clock.rs`), for 30 seconds at most in all, on
  Linux. One that fails each time so, and never without, is red: hold its clock (below), or give the code a
  function that says whether to go on, as `made_while` in `crates/os/src/pasta.rs` has.
- **It holds when another of its threads is held up**: `cargo xtask shake` then runs each once with the first `rename` and the
  first `accept4` of every thread held up for 0.7 seconds by `strace` (`xtask/src/shake_held_up.rs`), for 60 seconds at most
  in all, on Linux. Red: it counts on a thread to be done by some time. Wait for the thing itself (a channel, a join, a line),
  let the stand-in answer inside the wait, or hold the clock; never a wider limit.
- **Read its last lines**: a test that needs root or builds images is left out, and `none failed` is not about it. They name
  the ones you added or edited, and say how to run them.
- **So does a test that makes a container**: `cargo xtask shake --containers` runs those of `weft-adapter-runc` you added or
  edited, as CI does, and `--test <name>` one alone. Red: let it wait for what the runtime itself says (a line, an exit,
  a file), not for a time.
- **So does a test of a script under `tools/`**: `cargo xtask shake` runs those you add or edit too, as CI does, and
  `--script <file>` one alone. Let it wait for what the script says, or hold the clock: a `date` and a `sleep` of the test's
  own first in `PATH`, node's mocked timers and `Date.now`.
- **So does a dashboard scenario**: `cargo xtask shake --dashboard` when you add or edit one or a step of one, as CI does
  (`--scenario <file>:<line>` for one alone). Let it wait for what the page itself says. A step that records what a page
  asks for, or leaves a second tab waiting, starts on a page that reads on no timer, and waits until that one is drawn:
  Projects and Deployments read again every 2 to 3 seconds while anything is building, and in the demo something always is
  (`askedByEach` in `web/dashboard/tests/steps/demo.ts`).
- **A test that holds code to a time limit, or counts how often it asks again, has a clock of its own**: a busy machine
  uses up 10 ms, or 2 seconds, while the code is right. In Rust `#[tokio::test(start_paused = true)]` and tokio's
  `Instant`; over a real socket, where the limit must not pass, also a blocking task, as tokio moves that clock on while
  nothing else runs (`client_tests.rs` of `weft-adapter-nameserver`). With one, a test that waits for the limit to run out
  waits for ever. The rule pack refuses a limit of a second or less on the real clock (`test-holds-code-to-a-second`), and
  its note says what to hold instead. It reads two shapes:
  - a wait, `timeout(..)`, `recv_timeout(..)` or one of `Limit::of(..)`, with `.expect(..)` or `.unwrap()` on the wait
    itself (after `.await` too), or with `.is_ok()` on it inside an `assert!`. One judged any other way it does not see,
    such as `assert_eq!` on the wait, or its result looked at on a later line;
  - a measured time, only inside `assert!` and under the names `elapsed`, `took` and `waited`.

  A limit that has a name, or is given to the code under test, it cannot see: `cargo xtask shake` does, where it is 0.7
  seconds or less and is reached at one of the first looks at the clock. It does not see a longer one. A test
  that counts on a thread of its own to be done by then it sees where that thread renames a file or takes a connection. One
  that counts on a program so it does not see.
  In a script that asks `date` (not `SECONDS`, which nothing in `PATH` moves), a `date` and a `sleep` put first in its `PATH`
  (`tools/lib/try-release_test.sh`).
- **A limit that only means "this never comes" counts the time that ran**: a machine can stand still for a minute while its
  clock goes on. `Limit` of `weft_testkit::time_that_ran`: `is_over()` in a loop, `wait_for(future)` for `timeout`,
  `recv(&receiver)` for `recv_timeout`. The rule pack refuses the clock itself (`test-limit-counts-a-halt`); its note says
  how a line about a real time keeps it.
- **What must succeed within the product's own limit is given one no halt uses up, or a paused clock**: that limit counts
  the halt too, and the rule pack does not see it. The router's tests get `Waits::GIVEN`, ten minutes for each
  (`bins/router/src/waits.rs`), and name a short one only where a test is about it running out.
- **A step you change is tried in scenarios that use it**: `cargo xtask scenarios` names them after those the change adds
  or edits, at most 12 of `weft-features` and 4 of the dashboard. A step is its words, its function and the comments
  right above it; those come first. A change elsewhere in its file, such as in a helper, counts for every step there.
  What was left out is said on stderr, and so is a file the steps use that holds none (`world.rs`): run some by hand.
- **`TMPDIR` is a link in the tests of `xtask`, `weft-cli` and `weft-folders`, as on a Mac** (`tools/lib/linked-tmp.sh`, run by
  nextest): compare a path after `canonicalize`, `realpath` or `fs.realpathSync`.
- **A test of xtask's gets at a file of the repository through `crate::own_tree::file("<path from the root>")`**, which
  refuses one whose change would not start the test, and says the line to add (`xtask/src/own_tree.rs`).
- **Never skip, delete, `#[ignore]` or loosen a test to get green.** `@pending` marks a scenario whose surface
  does not exist yet, and nothing else.
- **A Rust test that needs a tool this machine has not got may say so and return, but never in CI**, where returning counts
  as passed and nobody sees what it printed. Before the print, `assert!(std::env::var_os("CI").is_none(), "<why CI can always
  run it>")`. What CI's test job has no tool for, a gate that has it tries, as `xtask/src/rule_pack_past.rs` does with
  ast-grep. The rule pack refuses the rest (`test-passed-over-in-ci`), and its note says what else to do.
- **Words that tell a person what to do, or where to look, are followed by a test in every state they are said in**: it
  updates the agent they name, opens the list they point to, takes each cloud they are said of. Then what they were about
  is gone, and what they name is there. If not, change the words.
- **A security claim needs a test that tries the attack**: the forged header, the other tenant's token, the
  revoked session.
- **Doc examples are not run** (`doctest = false` keeps CI fast); put examples in tests.
