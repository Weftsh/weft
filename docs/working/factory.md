# The factory

Agents take a PRD to production here, and this says who does what. Each one is a cloud routine named `Factory: <name>`, in
the maintainer's list at <https://claude.ai/code/routines>. They do not talk to each other: **a label on an issue or a
pull request says whose turn it is, and putting it on starts that agent.** The newest label is where the work is.

PRDs and what only the maintainer may read are on a private board, another repository. This one is public: nothing from
the board comes here, not even a link.

## Find your place

| You are | Your job | You are done when |
| --- | --- | --- |
| A session a person started, with a change to land | Build it, open the pull request, get CI green | It is out of draft and you added `needs-qa`. The factory has it from there |
| A session on a pull request the factory has | Leave its branch alone. To take it back, make it a draft and take its label off first | It is ready again, with `needs-qa` |
| An agent of the factory | The one row with your name below, and nothing from another row | You put on the next label, as the very last thing you do. Only the reviewer beside QA puts on none: it is done with its verdict |
| Somebody with a bug or a wish | Open an issue here, with what you saw and what you expected | It is open. A team member's goes to the issue checker within the hour, anyone else's waits for the maintainer |
| The maintainer | Drop PRDs, pick the designs of a new PRD, answer `needs-lundin` | See "What the maintainer does" |

## The way through

```
PRD on the board: prd -> Planner -> an epic here, with child issues
issue:            needs-check -> agent-ready -> building -> a pull request
                      a new screen without a design: needs-design -> agent-ready
pull request:     needs-qa -> QA tester -+-> review-pass -> merged -> deployed -> watched
                           -> Reviewer  -+-> needs-fix -> needs-qa again
```

QA and the reviewer start together on `needs-qa`, and each writes its own verdict. What both found goes to the fixer in one
round. The merger then holds the pull request from `review-pass` until it is merged.

Every push starts at `needs-qa` again: QA's and the reviewer's verdicts each name one commit, and count for that one. They
still hold after merges of `main` that git makes by itself, and after nothing else ("What holds it").

## Labels: whose turn it is

| Label | On | Whose turn |
| --- | --- | --- |
| `prd`, `plan-approved` | the board | Planner. Only the maintainer adds these |
| `needs-design` | the board, or an issue | Design explorer |
| `needs-check` | issue | Issue checker |
| `needs-plan` | issue | Planner: split it or write it again |
| `agent-ready` | issue | Nobody yet: it waits for the coordinator to give it a slot |
| `building` | issue | Builder |
| `needs-qa` | pull request | QA tester and reviewer, side by side |
| `needs-review` | pull request | Reviewer: it has QA's verdict and lacks the reviewer's |
| `needs-fix` | pull request | Fixer |
| `review-pass` | pull request | Merger. It goes on once both verdicts pass, by the one of QA and the reviewer that moves the label or by the coordinator. The deploy watcher adds it on a revert of the newest merge |
| `needs-lundin` | issue, or a pull request from a stranger's fork | The maintainer, whom Questions asks. No other agent goes on with it. Never on a pull request of ours |
| `stop-all` | any open issue | Nobody: all of the factory stands still until it is closed or the label is off |
| `urgent` | issue, pull request | Says no turn: it is taken before the others |
| `hold` | pull request | Says no turn: a draft nobody goes on with, and no agent touches it |

An issue or pull request has one of these at a time, and `urgent` and `hold` can be on beside it. They say which stage
something is in, never which module. `epic` marks the parent of a PRD's issues, `gardener` and `posthog-fix` say who
opened a pull request, and `review-maxed` that three reviews ended in BLOCK.

**The state label goes on last and alone.** Each label set on an item that already has its state label starts one more run.

## The agents

| Agent | Starts on | Does | Never |
| --- | --- | --- | --- |
| Planner | `prd`, `plan-approved`, `needs-plan` | Turns a PRD into an epic and small issues in the order they are built, and cuts what came back. Asks when the PRD leaves open what gets built | Writes code |
| Design explorer | `needs-design` | Three designs of a screen, at 1280 and 375 pixels, on one private Claude whiteboard for each issue. For an issue here it picks one, comments it under "Design" with the whiteboard's link, and sets `agent-ready` | Picks for a new PRD, or copies anybody's code or pictures |
| Issue checker | `needs-check` | Sees that an issue is true, still needed, small, and has a "Done when" that can be tested. Sends a new screen without a design to the design explorer | Builds it |
| Coordinator | every merge, a pull request to `main` that is opened or leaves draft, and every hour as the backstop | Runs a script that gives each issue and pull request its next label | Judges the work |
| Builder | `building` | One issue, one small pull request, green, then `needs-qa`. An issue whose screen needs a design and has none goes to the design explorer in place of being built | Builds what the issue does not ask |
| QA tester | `needs-qa` | Uses the change by hand on the real programs, with Stripe's test mode for billing. Looks for overlap with the other open pull requests. Its pictures are on one private Claude page for each pull request, "Pictures #N", which the verdict links. Writes `TEST VERDICT: PASS` or `BLOCK` | Reviews code, or puts pictures in the repository |
| Reviewer | `needs-qa`, `needs-review` | Reads the diff by `REVIEW.md`, with its design review for whatever has something to look at. Looks for overlap with the other open pull requests, and judges whether a changed rule or check makes sense in the long run. Writes `VERDICT: PASS` or `BLOCK` | Changes code, or a label when it runs beside QA: there QA puts on the next one |
| Fixer | `needs-fix` | Conflicts, failed CI, findings: a test that fails first, then the fix, one push | Loosens a test or a check |
| Merger | `review-pass` | Holds the pull request until it is merged: merges `main` in, resolves conflicts, gets CI green, and merges by a script that looks again at everything. Gives it back only when the code itself has to change | Overrules the script |
| Deploy watcher | every merge | Watches production for 15 minutes. If it got worse, opens the revert | Merges it |
| Releaser | every hour | Decides when a release is due, checks it, publishes it, moves our servers to it by a pull request of one line, and takes it back when it is bad | Publishes a release that did not pass the release steps (`docs/working/flow.md`, step 12, and decision 0174) |
| Release watcher | every hour | Installs what was published as a user would, and reports what is broken | Releases |
| PostHog fixes | every hour | The worst new production error: a test that repeats it, and a fix. Marks its PostHog issue resolved once the fix is live | Guesses at a cause, resolves an issue whose fix is not live, or touches another product's |
| Gardener | every hour | Reads the comments of every pull request, the review agents' too, and turns a mistake that keeps coming back into a check, or into prose where no check can hold it | Has more than one pull request open |
| Questions | `needs-lundin` | Asks the maintainer in Slack, waits for the reply in the thread, writes the answer on the item and gives it back to the agent that asked | Answers for the maintainer |
| Scoreboard | every morning | One message to the maintainer: what waits for them, what is stuck, what is off target | Changes anything |
| Inbox watcher | off, until its mailbox label is there | Turns alert mails into issues on the board | Reads any other mail |

## The scripts

What the agents do the same way every time is a script in `tools/factory/`, with its tests beside it. `--help` says how to
use it. `cargo xtask check` holds this table to what is there.

| Script | Who uses it | When |
| --- | --- | --- |
| `brief.py` | Every agent that works on one issue or pull request, and anybody who wants to know how one stands | First, in place of asking GitHub for its labels, "Done when", verdicts, findings, checks, what failed in CI and the open `urgent` issue that has it, conflicts, whether its review needs the line `Architecture: sound`, a sentence of its own text that says it is not finished, a step of its own that the walk found red, and who else changes the same files |
| `claim.py` | Every agent that a label starts, except the reviewer when `needs-qa` starts it beside QA: an item has one claim, and there it is QA's. That reviewer neither claims nor moves | Before it begins, to claim the issue or pull request (`mine`, or stop), and as the last thing it does, to move it to its next label. To `needs-fix` only with something to fix: a BLOCK with no "Fixed:" after it, a failed check, a conflict, or `--why "<reason>"`, which it writes as a comment. Else it answers `no-reason` and changes nothing. A fixer whose pull request only waits for something open is told `waits` and its number, and gets no claim: it stops, changes nothing and leaves `needs-fix` on. A pull request whose own text says that it is a draft, or that its proof is still to come ("The numbers follow."), is not given to QA: the answer is `unfinished` with that sentence, and no claim, and QA gives it to the fixer with `--why`. Nor is it moved to `needs-qa` from another label: finish the text first. One whose own step of the walk is red is `unfinished` too, with that step, but only when it is claimed: "The check `walk`" below |
| `gates.sh` | Builder, fixer | When CI's answer has to be repeated here, in the background, and not before each push (decision 0250): it installs the tools the gates need, runs every gate the change reaches (`cargo xtask affected`), and says only what failed, why, and what repeats it |
| `merge.py` | The merger | On each pull request it claimed: `--act` to merge the commit it looked at or hand it on, `--to-fixer "why"` when it cannot repair it. Its last line says what to do next |
| `pictures.py` | QA tester | When a change has something to look at: it makes the page of the before and after pictures, and lists the files to publish. The pictures lie in a folder outside the repository |
| `stack.sh` | Builder, fixer, QA tester, and anybody who uses a change by hand | When the real programs are needed, in the background: `up` takes a machine to a running stack (`tools/e2e/`) and says when it is ready, `up --keep-data` puts the checkout's programs on the data that is there, as a migration is tested, `down` stops it |
| `left_open.py` | A workflow, `factory-restarts.yml`, after `restart.py`. No agent | A review passed and left a `[Should fix]` or `[Blocker]` that nobody with write access answered in its thread, or its last `VERDICT: PASS` says more under `- Should fix: N` than had no answer on a line when it was written (GitHub takes no comment on a file that is not in the diff), and the pull request was merged to `main` in the last six hours: it opens one issue for all of that pull request's, "Left open by the review of #N", with `needs-check`. Leave that title as it is: by it the script knows that the issue is there, closed or not. During `stop-all` it opens nothing, and what was merged more than six hours before the end of that gets no issue. By hand without `--act` it only prints what it would open. A verdict without that number is an `error`, with its link. There `FACTORY_ACCOUNT` says whose findings, answers and verdicts count; without it, as in the workflow, those of every account with write access do. It needs `brief.py`, `claim.py` and `restart.py` beside it |
| `main_again.py` | A workflow, `main-again.yml`, when a CI run on `main` fails, or a CI run or a deploy is cancelled. No agent | It asks for the CI run or the deploy of `main`'s newest commit again when an older one's took its place (decision 2195). It runs the failed jobs of its red run again, once, and starts the deploy when they pass and GitHub does not (decision 0267). The deploy watcher opens its issue for the first attempt either way. It needs `claim.py` beside it and `tools/lib/main-runs.sh` |
| `older_runs.py` | A workflow, `older-runs.yml`, when a run of a pull request is asked for. No agent | It ends the runs an older push left, since each commit has its own (decision 2184). It needs `claim.py` and `main_again.py` beside it |
| `release.py` | Whoever releases | `due`, before anything else of a release (step 12 of `docs/working/flow.md`): whether one is due, from which commit, and what speaks against it. Its exit code is the answer: 0 yes, 1 no or it cannot say, 2 nothing to do yet. `branch <version>` prints the notes the release's section is to be written from, and with `--section <file>` and `--apply` opens `release/v<version>`: the commit `due` names, or the one of `--commit`, and one on top that gives `CHANGELOG.md` the section. It refuses a section that leaves out a note, and never changes a branch that is there. 0 the branch is there with its section, 1 refused, 2 it waits for the entries, for `--apply` or for a commit to release. `contents <version>`, once the release's branch is there: every pull request in it with both verdicts, and first what somebody has to read because QA or the reviewer did not pass it as it was merged. 0 nothing is left to read, 1 something is. `suites <version>` starts the heavy suites, the walk and the rehearsal the release waits on, those that are missing on its newest commit, and says how each stands. `publish <version>` starts the Release workflow, on `main` with that commit, once all of them passed, a committed walk or `--unwalked "<reason>"` standing in for the suite's, and `--read` names what `contents` lists to read, and says when the release is out. Both start a run only with `--apply`, and what failed only with `--again`: 0 all passed, or it is out, 1 something failed or speaks against it, 2 look again later. `section <version>`, once it is out: opens the pull request that brings its section back to `main`'s `CHANGELOG.md`, with `needs-qa`, and only with `--apply`. 0 `main` has it, 1 refused, 2 the pull request is open. It names every other file of the release that `main` has not as the release has it. `servers <version>`, once it is out: opens the pull request that moves the hosted servers to it, with its section where `main` has none, and `servers --back <version>` the one that takes them back to an earlier release (decision 0245). Both with `needs-qa`, and only with `--apply`. 0 `main` names that release already, 1 refused or to be closed for another one, 2 the pull request is open. While one of them is open, `servers <version>` refuses; `--back` never waits, and names the one to be closed. Two called at the same moment can both open one: the last line says which to close, and the newest way back stays. `finish <version>`, last of all: comments "Released in v<version>", with the link to the release, on each closed issue that a pull request in the release says it closes, once and only with `--apply`. 0 every comment is there and `main` has the section, 1 refused or broken off, and the next call writes only what is missing, 2 comments are missing without `--apply`, or `main` has not the section yet. `contents`, `publish` and `finish` need `FACTORY_ACCOUNT`. All need all of `tools/`: see below |
| `restart.py` | A workflow, `factory-restarts.yml`, whenever a CI run ends. No agent | An agent did not come: see below. By hand without `--act` it only says what it would do. It needs `claim.py` beside it |
| `usage.py` | A hook at the end of every run. Every agent whose session has more than one repository | There no hook runs, so it is the last command of all, after the next label: see below. It records how many tokens the run used (decision 0249) |

Run them from `main`, whatever branch you are on. A branch may hold an older script, or a change to one that nobody
reviewed, and all agents must claim by the same rules for a claim to hold. Each script is one file, so a copy is enough:

```sh
git fetch -q origin main && dir=$(mktemp -d) && git show origin/main:tools/factory/claim.py > "$dir/claim.py"
FACTORY_ACCOUNT=<the account the factory acts as> python3 "$dir/claim.py" --help
```

`release.py` uses `tools/lib/` too, so it takes a copy of the folder, and runs inside a checkout with its whole history:

```sh
git fetch -q origin main && dir=$(mktemp -d) && git archive origin/main tools | tar -x -C "$dir"
python3 "$dir/tools/factory/release.py" Weftsh/weft due
```

Claude Code reads a repository's hooks only in a cloud session that has that one repository. With a second one beside it,
the last command of a run is this. With one, its documentation says the hook runs, but no run here has shown it yet: until
one has, run it there too. It needs `FACTORY_ACCOUNT`, changes nothing on the issue or the pull request, and does no harm
where the hook ran as well. No file of the branch you are on runs in it (`-I`, and no git hooks):

```sh
cd <the checkout of weft> && git -c core.hooksPath=/dev/null fetch -q origin +refs/heads/main:refs/remotes/origin/main
usage=$(git show origin/main:tools/factory/usage.py) && python3 -I -c "$usage"
```

## When a start is lost

A label starts its agent once, and that start can be lost, or late: claude.ai drops GitHub's events above an hourly limit,
and agents have waited 35 minutes for their machine. An issue checker therefore goes on to the next free issue when it is
done, up to eight, and the coordinator's hourly run starts again what waits and has nobody on it. For pull requests,
whenever a CI run ends, `restart.py` looks at every open pull request as it is. One that has `needs-qa`, `needs-fix` or
`review-pass` for an hour, and that no agent claimed since, gets that label taken off and put on again, and so every hour
until one comes (decisions 0255 and 0260). With no CI run, only GitHub's schedule starts it, which comes hours late or not
at all, or you: `gh api -X POST repos/Weftsh/weft/actions/workflows/factory-restarts.yml/dispatches -f ref=main`.

- **It leaves alone**: a draft, a pull request from a fork or with `hold`, one that says it waits for #N while #N is open, a
  label somebody else took off, and everything during `stop-all`.
- **To say that a pull request waits**, begin a line of its text, or of a comment by one of us, with `Waits for #N`,
  `This waits for #N`, `This pull request waits for #N` or, as on an issue, `Blocked by #N`, in bold or not, with more
  numbers if need be (`Waits for #1 and #2`). In the middle of a sentence it does not count. A fixer that comes while one of them is open is
  told `waits` by `claim.py`, unless there is a BLOCK, a reason in words or a conflict to work on, and stops. That leaves no
  claim, so `restart.py` starts a fixer again once all of them are closed.
- **After three tries in a row** that started nobody, the open issue "Pull requests whose next agent does not start" names
  it, with `needs-lundin`. There is one such issue for all of them. The tries go on.
- **To start an agent again yourself**, or from the coordinator: `claim.py REPO LABEL NUMBER --to LABEL`, the same label
  twice. It holds the lock the script looks for, and says `taken` when the label was put on or claimed in the last ten
  minutes. Taking a label off and putting it on by hand holds no lock.
- **A second start does no harm**: `claim.py` tells the agent that comes second `taken`. The reviewer that `needs-qa` starts
  beside QA claims nothing, so a second one of those reads the change once more.

## What starts, and in which order

- **An issue starts when nothing else is in the modules it names.** The coordinator works that out on every run, from the
  issue's "Where" and the files of the open pull requests: one piece of work at a time in a module. It reads full paths
  only, so `agent-ready` is put on with `claim.py REPO LABEL NUMBER --to agent-ready`, not by hand. That answers `unplaced`
  and changes nothing while "Where" names a file of `main` without its folder: write the paths it says in place of the short
  names, and move a file that is only read or copied to "Read first".
- **Order**: `urgent` first, then what the most other issues wait for, then the oldest.
- **Stuck pull requests come before new work**: open for more than three hours, or blocked twice. They hold only their own
  modules.
- **`Blocked by #N`**, on a line of its own, makes an issue wait until that one is closed. It is only for what cannot be
  built or tested without the other: no chains, and no pull request on top of another.
- **No collisions**: the builder, PostHog fixes and the gardener open no pull request in files that an open one changes.
- **A screen has a design first** when an issue adds one or changes much of one. The issue checker, or the builder when it
  comes that far, gives an issue without one `needs-design`. A repair, a speed-up, a changed word, or
  one more line, field or button on a screen that exists needs none, and `urgent` does not wait for one. Other sites and
  component libraries may give ideas. Weft's own rules decide: `@weft/ui`, and "Design review" in `REVIEW.md`.
- **A release starts every four hours** when something merged since the last one. The watch of the release before does not
  hold up the next.

## The check `walk`

`walk` on a pull request is a machine that used what the change reaches. It is not CI: red, cancelled or still running, it
stops no merge and is no reason for `needs-fix`, but for a step of the change's own (below). `gates` and `signed` are asked
for as ever. Who does what with it:

- **The builder** reads it before the pull request leaves draft: a draft that changes `tools/walk/areas/<area>.mjs` is walked
  in those areas, and a red step of theirs is mended first. One still under way is not waited for once CI is green.
- **QA reads it.** A failure the change caused is a finding, and QA's verdict is `BLOCK`. One the change did not cause is an
  issue of its own. When QA is done and `walk` is not, QA does not wait for it.
- **The fixer** reads it when QA's verdict names it.
- **The merger** leaves it alone, and `merge.py` does not look at it. `brief.py` says on a line of its own how it stands.

**A step of its own that is red holds a pull request back from QA**: one in an area whose file it changes. `claim.py` answers
QA `unfinished` and names the first, and QA hands it to the fixer. What is judged is the newest `walk` on the newest commit
that ended green or red, so the red one of a draft counts while the next still runs. Skipped, cancelled, under way or not
there, or red for other areas alone, it holds nothing up. When such a step fails for no fault of the change, the same commit
is refused again: the fixer brings a new one, which is walked again, by merging `main` once that has what mends the step. It
is never an empty commit.

The jobs before it, `walk-build` and `walk-runner (<n>)`, are the walk's too, and no more CI than it is. `walk`
holds the whole answer, also of a runner that died, and is there once they are over.

## A bug is fixed for everyone

A bug's issue names the cause, the same mistake elsewhere, and the earliest check that would have caught it. The builder
adds that check, the reviewer blocks a fix of only the one spot, and the gardener turns what is left into rules.

In a pull request, `PostHog-Issue: <id>` means "this fixes it": once it is merged and live, PostHog fixes marks that issue
resolved and says so there. `PostHog-Related: <id>` is for one that only makes the next error say more. An error that comes
back opens its issue again: the fix did not hold, and it is taken first.

## Limits

- Runs work side by side, each started by its own label, and claim an item before they begin (`claim.py`, the "eyes"
  reaction), so that two never do the same work on one. Only the reviewer beside QA claims nothing.
- At most eight issues start in an hour. Ten pull requests are tested and ten are fixed at once, and five plans are made.
- About 400 changed lines with tests, better 200. Larger goes back to the planner.
- From the second round the fixer changes the approach in place of mending one finding at a time. From the fourth the plan
  was wrong: the issue goes back to the planner to be cut, and the pull request is closed as replaced by it.
- PostHog fixes and the gardener keep one pull request each. What else they find becomes issues with `needs-check`.
- Two hours at one label (three at `building`) with nothing to show: it is started once more. After that an issue is
  `needs-lundin`, and a pull request gets a new fixer, which goes on from the last one's comment.
- A pull request from outside the team, or from a fork, starts at `needs-lundin`: no agent runs a stranger's code before
  the maintainer let it in. An issue from outside gets no label until the maintainer adds `needs-check`.
- A draft is left alone, and so is a pull request with no label whose CI fails or that conflicts, for an hour after its
  last push: whoever is on it is still working.

## Nothing waits for a person

No step before a merge names a person (the maintainer, 22 December 2026). What fails gets fixed. What nobody decided yet is
settled by the agent that has the pull request: the choice that is easiest to undo, written in `docs/decisions/` when it is
one. What cannot be proven before it is live goes in off, or refuses with a clear message. The one exception is a pull
request from a stranger's fork, which the maintainer lets in before any agent runs its code.

Two kinds of change ask more of a verdict:

- A data migration needs QA's `Migration tested: yes`, from a run on a stack with data in it.
- A change to the rules, the checks or the pipeline, or to the code of sign-in, permissions, secrets or billing, needs the
  reviewer's `Architecture: sound`: what made it necessary, what it lets through that was refused before, whether it keeps
  the layers, and whether we would still want it in two years. No other line of the verdict may begin with
  `Architecture:` and say something else. `merge.py` holds the list (`asks_for_sound`):
  `CLAUDE.md`, `REVIEW.md`, `docs/working/`, `architecture.json`, `xtask/`, `.github/`, the scripts in `tools/`,
  `tools/lib/`, `tools/factory/` and `tools/walk/` (not its areas and recordings), what configures a linter, a test run or
  the toolchain, and code whose path names a session, a token, a secret, billing or the like.

## What holds it

GitHub asks every pull request to `main` for `gates`, `signed` and `factory` (decision 0242). `factory` is green when
`review-pass` is on and both verdicts pass the newest commit, with `Architecture: sound` for a change to the rules, the
checks or the pipeline, or to the code of sign-in, permissions, secrets or billing. The check and the merger read which
files those are from one list, in `merge.py`, and when the check cannot ask it, it is red. A verdict on
an earlier commit counts while all that came after it are merges of a commit `main` has been at, each exactly what git
makes of its two parents. Only `CHANGELOG.md`, `skills/weft/reference.md` and `docs/openapi.json` may differ, because CI
compares them. `merge.py` holds that rule for the check and the merger both (decision 0256). What cannot be found out does
not count, and a pull request with a data migration needs both verdicts on its newest commit.

The merger asks for more than that: green CI and no conflict. When `main` has moved since that CI, `merge.py --act` also
runs `cargo xtask check` on the pull request joined with `main` as it is now, in a folder of its own under `~/.cache/weft`,
once nothing else stands in the way. It takes half a minute to a minute, and needs Rust on the merger's machine. When both
sides changed what is compiled (a `.rs` file, a `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` or a file in `.cargo/`),
`main` since that CI and the pull request since it left `main`, `cargo check --locked --workspace --tests` runs there next:
two that are each green need not compile together (#600 and #601). It takes some minutes the first time.

When both sides added a file in `crates/adapters/postgres/migrations`, in those same two stretches, neither check runs and
the answer is `repair`: `main` is merged in first, so that CI runs the two migrations on one database (decision 0112).

A check that fails is the merger's to repair, and one that cannot run is an error. So is one that hangs: the first has three
minutes, and the compile what is left of the script's ten. A compile cut off before it had seven is no error: the answer is
`wait`, and the next run goes on from what is built. Checks that passed are followed by a new look at everything. What is
left are the seconds between that look and the merge, in which `main` can still move: GitHub holds a merge to the pull
request's commit and not to `main`'s. CI on `main` finds what comes of that.

A revert that undoes exactly the newest merge, and nothing
in the database, needs no verdicts. Any other revert does: it starts at `needs-qa`.

## What the maintainer does

- **Start work**: an issue on the board with the PRD, or a link to it, and the label `prd`. Building starts by itself.
- **Pick a design**, only for the screens of a new PRD: answer A, B or C and what to change, then `plan-approved`.
- **Answer `needs-lundin`**: reply in the Slack thread, and Questions does the rest. Or answer on the issue and put back the
  label it had. On a stranger's pull request, read it, and
  let it in with `needs-qa` or close it.
- **Stop everything**: `stop-all` on any open issue.

A phone notification comes only for what is critical: production broken for users, a security hole or a leaked key, data
that may be lost, or `urgent` work that stands still until the answer.

## Changing the factory

What an agent is told is in its routine, not in this repository. Who changes a routine changes its row here in the same
sitting. A new agent gets a label or a time of its own, a row here, and no job that another one has.
