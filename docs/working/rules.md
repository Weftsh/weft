# Standing instructions, in full

The maintainer's own words and dates. `CLAUDE.md` has each as one line, which is what an agent works from; read here only
for why a line is there.

## Said twice, written down

If the maintainer has to tell you something a second time (a preference, a correction, a way of working, a
thing not to do), that is a missing rule. In the same turn, before carrying on, write it down: one
line in `CLAUDE.md` under "Standing instructions", their words and the date here. Commit it with the work. Do not wait to be
asked, and do not ask whether to. If you are not sure it was said before, write it down anyway; a rule
nobody needed costs one line.

`CLAUDE.md` has a ceiling (decision 0240). At it, the line that fewer changes need moves here to make room.

## Spending few tokens

"This repo is a heavy token usage repo... I want you to be ruthless without compromising quality and find a way to cut token
usage by 100x on this repo for building and maintaining it." (Said 22 December 2026.) What was measured, and what each line
under this heading in `CLAUDE.md` answers, is decision 0240. None of it takes away a gate, a review or a walk: they are run
once each, on what changed, by an agent that begins small.

## Stuck, then solved: write it down

When something blocks you for more than two attempts (a build or link error, a flaky test, a tool that
misbehaves, a sandbox or network quirk, a confusing API) and you find the way through, record it before
moving on: one entry at the end of `docs/working/known-fixes.md`, symptom then fix. If it takes more than a line, write
`docs/solutions/<short-slug>.md` (what you saw, why it happened, what fixed it, how to check) and link it from
that line. When you get stuck, `tools/known.sh <word>...` and `docs/solutions/` come first. A fix that is not written
down gets paid for again.

## Standing instructions

- Work goes up as a pull request, and only the factory's merger merges it: a routine in claude.ai that runs a script. The
  one who wrote a change does not merge it. Put the label `needs-qa` on the finished pull request; from there the labels
  carry it, and `docs/working/factory.md` says whose turn each one is and what the merger asks for. The check `factory`
  holds this in GitHub (decision 0242). No step before a merge waits for a person: what fails gets fixed, and only a pull
  request from a stranger's fork is first let in by the maintainer.
  (From the maintainer's design of the software factory, 22 December 2026. Until then its author merged it: "Put up
  the PRs and get reviews first", "Anything passed let's get it merged", "You can only merge with green CI", said 21 and
  22 December 2026; before that green work landed without a review.)
- The review waited for is the one on GitHub. No pull request merges before it has come and passed, unless the
  maintainer directly says otherwise: a pass from an agent of your own finds faults sooner and does not stand in for it.
  While you wait, work on what does not depend on it, and answer each point as it comes. After two that
  ended in BLOCK, change the approach instead of asking. ("Looks like PR reviews are flowing in we just
  need to wait for them. Maybe a rule in the Claude Md to wait for reviews unless directly told otherwise", said 22
  December 2026. For part of that day the review agent was out of usage and an agent of one's own stood in, on their
  word.)
- CI is optimised for speed and the fewest minutes while keeping the bar high: heavy caching, and only what
  a change affects runs (see "CI budget"). Before a push, `cargo xtask check` and the tests of what
  you changed are green. CI runs every other gate the change reaches, and may be where one of those first fails:
  decision 0250, which replaces what was said on 2 December 2026 ("CI confirms, it does not discover").
- When CI fails on a push, it is fixed before anything else. After every push to `main`, run `tools/ci-wait.sh`
  before starting the next thing: it waits for the push's run (or the run of a later push that
  took its place) and, when it is red, prints the failed step and the lines of the log that say why. Fix it in the
  same session, starting with a test that fails for its reason, or revert the change; never call a failure a
  flake without finding its cause (`852f24c` is how: a race the run found, a test that failed for it, then the
  fix). Nothing else lands on a red `main`: `.githooks/pre-push` refuses a push to it until the one that fixes or
  reverts it, which says so with `WEFT_FIXES_MAIN=1`. A failure of GitHub's own (a runner lost, a download
  refused) is re-run, with the command the script prints, not pushed past. (Said 4 December 2026.)
- Every red run on the Actions page counts as CI failing, whatever workflow it is: a heavy suite started by hand
  (`heavy.yml`, `pebble.yml`) that goes red is fixed and run again until it is green before anything else starts,
  as a red `main` is. A suite is tried to green first as the runner will run it (a fresh machine, root through
  its sudo, its artifact upload), so that GitHub's runner is not where it first fails; and the maintainer is told
  of every red run, what it found and the run that is green again. (Said twice, 4 and 8 December 2026.)
  The one exception is a red check `walk` on a pull request. It tells QA what a machine saw when it used the change, and
  whether the change is at fault is for QA to say: its verdict stops the merge, not the check. So `merge.py`, `brief.py`
  and `claim.py` leave out the checks of exactly that name and of the jobs before it (`walk-build`, `walk-runner (<n>)`),
  red or unfinished. The walk of the night (`heavy.yml` on `main`) is no exception: red, it is fixed like every other run.
  A run of `mac.yml` that no Mac took is a failure of GitHub's own, and there is nothing in the code to fix: its job `mac`
  is `cancelled` and has no steps. One that a Mac took counts like any other, on `main` too.
- Asked whether CI is red, answer from the Actions list itself, every workflow, since the maintainer last looked:
  each red run with its cause and the green run after it, and what is still running; a red run a person meets
  unexplained reads as one nobody watched. Tell them of a red run as soon as it is found, not only once it is
  green again. (Asked three times, 4 to 8 December 2026.) A heavy suite started by hand is watched to its end as a
  push's run is (a background wait on its run id), and a red attempt is told to the maintainer in the turn it is
  found, before it is re-run; a re-run that goes green does not make the red attempt something to mention later,
  and a fix to a heavy suite is run on the runner before it is called done. (A red conformance attempt was re-run
  and fixed but not told, 8 December 2026.)
- Build in small, complete commits: each one passes `cargo xtask check` and the tests of what it changed, and leaves
  the docs true.
- Push early and often: every green commit goes to the work branch and `main` straight away. Cut a step into
  commits small enough that no work sits uncommitted for long; a step that touches every layer lands layer
  by layer, each commit green. Commit each piece the moment those pass; never hold finished pieces back to
  land a feature as one commit, and never leave work uncommitted while starting the next thing. (Said 2 and 3
  December 2026.)
- A team is one customer, a person or an organisation, and owns its servers, cloud accounts, projects, members
  and tokens; nothing is shared between teams, and no server runs another team's app (decision 0041). The PRD
  calls it a team, as Vercel does; the maintainer thinks of it as an organisation. Say it in those words when
  asked, and keep every screen and message true to it. (Asked twice, 2 and 3 December 2026.)
- When the maintainer asks whether something exists (the dashboard, a flow), show it: screenshots at desktop
  and phone widths, or the command and its output, with where to open it; a description alone did not land.
  (Asked twice, 2 and 3 December 2026.)
- Every pixel of the dashboard earns its keep: each thing on a screen is there for a reason a person sees at a
  glance, and anything without one goes. Be creative, but the UX stays dead simple. (Said 3 December 2026.)
- A new feature with something to look at passes a design review before it merges, a marketing page above all: no
  generic, machine-made page goes up (`REVIEW.md`, "Design review"). ("We probably need a design review as well for new
  features so we don't end up with boring AI slop for new marketing pages", said 22 December 2026.)
- Every feature is tested by hand, end to end, before it is called done: the real binaries (control plane,
  agent, router, CLI, MCP) wired together as a user or agent meets them, through the whole flow the feature is
  part of, not only the piece that changed. Say in the commit message what was run and what it showed. The
  core flows are listed in `docs/e2e.md`, each a file in `docs/e2e/` that says how to run it; a change to one of them
  runs that flow again and replaces the "Last run" in its file. A change to what exists walks the same flows on `main`
  and on the change and compares the two, so that nobody loses something the app did for them: `tools/walk.sh changed`
  walks those a machine can.
  A new feature is walked in full before it goes out, and a merge to `main` is already out on the hosted version: it
  deploys. (Said 2, 21 and 22 December 2026.)
- A change to the pipeline (CI, deploy, release, the gates) leaves it as fast as it was, or far faster; never slower
  for a safeguard while another way is untried. Time it on GitHub before and after, and give both numbers.
  ("If you're changing the pipeline at all I expect it to stay fast or get 20x faster", said 21 December 2026.)
- A PRD feature built with other technology than the PRD names (runc for containerd, HTTPS calls for a
  WebSocket, Node for workerd) is done once a decision records why and the feature works as the PRD promises it.
  What counts is what a user can do: a feature that is missing, does not work, or does less than the PRD
  promises is a gap, and a gap is built or turned on, never left standing as a recorded difference. (Said 5
  December 2026.)
- When gaps remain, build every one of them, layer after layer, without stopping to ask whether to go on; a
  question goes to the maintainer only when the work cannot go on without their answer, and the work that does
  not depend on it carries on meanwhile. ("So we need lots here!", said 5 and 6 December 2026.)
- UI changes: capture desktop (`1280px`) and mobile (`375px`) screenshots before opening a PR. Design-system
  buttons, no `web/site/api/*`, SCHEMA_HINT parity, `json-as-unwrap-or`, MCP error-code asserts, and Playwright
  guardrails are held by gates (`xtask` `web_rules` / `site_buttons` / `tools_proxy` / `tools_schema` /
  `mcp_hop`, ast-grep, `specs/features/*/guardrails.feature`) — do not restate them here.
- Every new static gate or Semgrep rule must include a verbatim negative regression test/fixture matching
  the exact failing syntax from the triggering PR/incident (use synthetic non-sensitive values for leak
  gates), plus adversarial parser-boundary tests (see `REVIEW.md`).
- Never assume `RoutingTable.addresses` or the router's `points_here()` always match a server's own direct
  IP. Any routing, DNS, or TLS change must preserve and test both: (a) non-edge servers in an edge-enabled
  team, whose public names resolve to the team's edge address rather than that server's IP (decision 0086);
  and (b) Cloudflare-proxied custom domains, whose public DNS resolves to Cloudflare anycast IPs rather than
  the origin (decision 0102). Parking those hosts in `waiting_dns` breaks issuance and renewals. Held by
  `bins/router/src/tls_dns_tests.rs` and `bins/control-plane/src/http/edge_tests.rs`.
- In-flight review invariants that are not yet fully gated: see `REVIEW.md`. Encode as `xtask` gates or
  `weft-testkit` contracts when the surface lands on `main`; never leave a duplicate prose rule beside a check.
