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
- **A walk counts by the suite or by the record** (added 2026-12-24, #365). The first job also takes the job `walk` of
  `heavy.yml` (decision 0243), found as the three are: succeeded, on exactly this commit. The walk somebody committed
  (decision 0237) counts as well, and either is enough. So `walk` is not in `WAITS_ON`: those three are needed whatever
  else is there, and a release that was walked by hand, or goes out with a reason in `unwalked`, needs no suite's walk.
  When GitHub does not answer, that is never a walk: the job goes by the record and the reason alone, and says so. Its
  page links the suite's run and names each step that was `known` to be broken or `not-here`, from the run's artifact
  `walk-steps`; none of them stops a release, and neither does that artifact when it is gone.
- **On the commit it releases, not the run's own** (amended 2026-12-25, #452). A release is started on `main` and given
  its commit (decision 0215), so the suites and the walk are read for that commit and never for `GITHUB_SHA`, which is
  `main`'s newest. They still run on the branch that holds it, `release/v<version>`, and the command a refusal prints says
  that branch. Which suites a release waits on is what `main`'s workflow says, whatever the commit's own copy has.
- **What stays outside it.** The PRD's other heavy suites run on a schedule of their own (chaos weekly, fuzz nightly)
  or on merge (the VM matrix), not by a release. The pentest before general availability is a person's work.

## Tested

- `install_tests.rs`: the Release workflow waits on exactly these three, and each is a job of `heavy.yml` by that
  name. A job renamed there fails this test, and until it is fixed the release refuses, naming the suite it waits
  on: it never publishes for want of a job. One beside it holds `walk` to be a job there, and the whole walk.
- `tools/lib/release-walk_test.sh`, against a stand-in for GitHub: walked by the suite, by the record, by both and by
  neither; a suite's walk that failed, was cancelled, was skipped, is running or is on another commit; GitHub not
  answering; no `walk-steps`; a walk of the run's own commit, which is none of the released one. `xtask/src/workflows_first_job_tests.rs` holds what the notes then say.
