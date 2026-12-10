# 0174: A release waits on the suites the PRD holds it to

Date: 2026-12-10. Status: accepted.

## Question

The PRD's testing strategy names three suites by a release, not by a push:

- the upgrade test runs on "every release candidate";
- load and benches run "before release";
- "any drop in pass rate blocks a release" of the vercel.json conformance corpus.

Each is a heavy suite, started by hand in `heavy.yml` (decision 0114). The Release workflow already refused to publish
a commit whose conformance judge had not passed on it (decision 0131). Nothing stopped a release whose upgrade test
had failed, or whose router had missed the PRD's latency targets, or that had never been tried at all. What makes a
release wait on all three?

## Decision

- **The Release workflow's first job reads the heavy suites' runs on its own commit.** It finds every run of
  `heavy.yml` with that `head_sha` and the jobs in each that succeeded. It publishes nothing unless all three passed
  there:
  - `conformance-judge`, which fails on any entry of `tools/conformance/deployed.txt` that did not deploy
    (decision 0131);
  - `upgrade`, Weft installed at the two releases before and upgraded to this commit with every app serving
    (decision 0116);
  - `load`, the router's overhead, a wake storm and the agent's memory held to the PRD's targets (decision 0118).
- **They may pass in one run or several.** `-f suites="conformance upgrade load"` runs the three at once, and a
  suite that went red is run again alone once it is fixed. Only a success counts: a skipped or cancelled job is
  not one.
- **Its error names what is missing**, and the command that runs it on the commit.
- **A rehearsal waits on none of them.** It publishes nothing, and it is how the workflow is tried before the first
  release.
- **What stays outside it.** The PRD's other heavy suites run on a schedule of their own (chaos weekly, fuzz nightly)
  or on merge (the VM matrix), not by a release. The pentest before general availability is a person's work.

## Tested

- `install_tests.rs`: the Release workflow waits on exactly these three, and each is a job of `heavy.yml` by that
  name. A job renamed there fails this test, and until it is fixed the release refuses, naming the suite it waits
  on: it never publishes for want of a job.
