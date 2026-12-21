# 0172: Every job has a span and a telemetry event

Date: 2026-12-10. Status: accepted.

## Question

The PRD's repo rules: "Idempotent, observable jobs. Every job has an idempotency key, a tracing span and a telemetry
event." Every job in Weft's queue has had an idempotency key from the start (`JobKind::idempotency_key`, decision
0003). Nothing was traced. Every process wrote lines with `eprintln!`, no line named the job it was about, and nothing
said when a job had ended or how. What counts as a job? What does its span carry? Where does its event go?

## Decision

- **A job is an entry in Weft's job queue**, the work the control plane hands to agents under leases:
  - a deploy's build;
  - a prebuild (decision 0094);
  - a rebuild on a server that lacks one (decisions 0017 and 0039);
  - a one-off command (decision 0083).
  
  Its idempotency key names the work, not the attempt.
- **Its span** is `job{id kind key project revision}`, where `kind` is `build`, `prebuild`, `rebuild` or `run`.
  - **In the control plane**, the use cases reach the queue only through `Traced`
    (`crates/application/src/traced_jobs.rs`). `Traced` queues, hands out, ends and expires each job inside its span,
    with one line each:
    - queued (or already queued);
    - handed to a server, with the attempt;
    - succeeded, or failed and why;
    - the server stopped responding.
  - The Rust rule pack's `job-queue-untraced` refuses a write to the queue in the application that goes around
    `Traced`.
  - **On the agent**, a claimed job is done inside a span with its id and kind, from the claim to the report, the
    thread that renews its lease included. What the agent says of the job goes through `tracing` in that span.
  - So a job's lines are found by its id, in the control plane's log and in the server's journal.
- **Its telemetry event** is `job.finished`, sent once, when the queue ends the job: an agent's report is taken, or
  its last lease runs out. It carries:
  - `kind`;
  - `outcome`: `succeeded`, `failed`, `stopped_responding` or `timed_out`;
  - `attempts`;
  - `seconds` from queued to ended;
  - `project`.

  The event goes two places:
  - **The log.** It is a `tracing` event with the target `weft::telemetry`.
  - **Product analytics (decision 0028).** Where the control plane is given a PostHog key, its telemetry layer sends
    the event under the project's team. Without a key it sends nothing anywhere.

  Why a build failed is never sent: that is the team's own output, and may hold its paths and names.
- **Where lines go.** The control plane and the agent write through `tracing-subscriber`'s formatter to standard
  error:
  - one line per event, with the spans it is in and its level;
  - no time, since journald and systemd stamp it;
  - no colour.

  A write that fails is dropped. The formatter would otherwise say so with `eprintln!`, which panics once the disk is
  full, and so ends the loop that logged (CLAUDE.md, "Known fixes"). Lines about anything but a job stay as they
  were.
- **What is not a job here**:
  - **An app's background jobs (decision 0057) and its crons** are the app's own work, kept per delivery in the
    project's own list. Sending each to product analytics would send what a team's app does, at the rate of its
    traffic, to a third party.
  - **The control plane's half-minute passes** (the autoscaler, moves, alerts) are loops. What they change goes to
    the activity log.

## Tested

- `JobKind::name` and `Lease::outcome` in the domain's job tests.
- `traced_jobs_tests.rs` follows jobs through the queue, against a recording subscriber
  (`weft_testkit::traced`). Each case checks every line the job's span carries and its one `job.finished` event:
  - a build queued, handed out and reported ready;
  - a build reported failed;
  - a job whose last lease ran out, reported again and expired again;
  - a claim with no job waiting.
- The rule's cases are in `.unslop/ast-grep/tests/job-queue-untraced-test.yml`.
- The agent's `claimed_tests.rs` has it claim a job from a stand-in control plane and records what it says: "taken",
  then "failed" and why, every line in the job's span with its id, kind, project and revision; and, where the control
  plane answers the report with a conflict, "failed (not reported: the lease was lost)".
- The control plane's `telemetry_tests.rs` passes a `job.finished` line through its layer and sends it under the
  project's team with what it carries, and never why the job failed; a line that is not telemetry, or names a project
  the control plane does not know, sends nothing.
- In both binaries, a test runs the formatter with its standard error on `/dev/full`: the line is dropped and nothing
  panics. Both tests fail with the formatter's own error reporting turned back on.
- By hand, e2e flow 161 (`docs/e2e.md`): builds that succeed and fail, a one-off command, and a lease lost with the
  agent paused, read in both logs and in a PostHog stand-in.
