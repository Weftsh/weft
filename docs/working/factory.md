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
| An agent of the factory | The one row with your name below, and nothing from another row | You put on the next label, as the very last thing you do |
| Somebody with a bug or a wish | Open an issue here, with what you saw and what you expected | It is open. A team member's goes to the issue checker within the hour, anyone else's waits for the maintainer |
| The maintainer | Drop PRDs, pick designs, answer `needs-lundin` | See "What the maintainer does" |

## The way through

```
PRD on the board: prd -> Planner -> an epic here, with child issues
issue:            needs-check -> agent-ready -> building -> a pull request
pull request:     needs-qa -> needs-review -> review-pass -> merged -> deployed -> watched
                      any of them can say needs-fix, and it starts at needs-qa again
```

Every push starts at `needs-qa` again: QA's and the reviewer's verdicts each name one commit, and count for that one. They
still hold after merges of `main` that git makes by itself, and after nothing else ("What holds it").

## Labels: whose turn it is

| Label | On | Whose turn |
| --- | --- | --- |
| `prd`, `plan-approved` | the board | Planner. Only the maintainer adds these |
| `needs-design` | the board | Design explorer |
| `needs-check` | issue | Issue checker |
| `needs-plan` | issue | Planner: split it or write it again |
| `agent-ready` | issue | Nobody yet: it waits for the coordinator to give it a slot |
| `building` | issue | Builder |
| `needs-qa` | pull request | QA tester |
| `needs-review` | pull request | Reviewer |
| `needs-fix` | pull request | Fixer |
| `review-pass` | pull request | Merger. Only the reviewer adds it, the coordinator once both verdicts pass, and the deploy watcher on a revert of the newest merge |
| `needs-lundin` | issue, or a pull request from a stranger's fork | The maintainer. No agent goes on with it. Never on a pull request of ours |
| `stop-all` | any open issue | Nobody: all of the factory stands still until it is closed or the label is off |

An issue or pull request has one of these at a time. `epic` marks the parent of a PRD's issues, `gardener` and
`posthog-fix` say who opened a pull request, and `review-maxed` that three reviews ended in BLOCK.

## The agents

| Agent | Starts on | Does | Never |
| --- | --- | --- | --- |
| Planner | `prd`, `plan-approved`, `needs-plan` | Turns a PRD into an epic and small issues in the order they are built. Asks when the PRD leaves open what gets built | Writes code |
| Design explorer | `needs-design` | Three different designs of a new screen, as pictures at 1280 and 375 pixels | Picks one |
| Issue checker | `needs-check` | Sees that an issue is true, still needed, small, and has a "Done when" that can be tested | Builds it |
| Coordinator | every hour, every merge | Runs a script that gives each issue and pull request its next label | Judges the work |
| Builder | `building` | One issue, one small pull request, green, then `needs-qa` | Builds what the issue does not ask |
| QA tester | `needs-qa` | Uses the change by hand on the real programs, with photos. Writes `TEST VERDICT: PASS` or `BLOCK` | Reviews code |
| Reviewer | `needs-review` | Reads the diff by `REVIEW.md`, and judges whether a changed rule or check makes sense in the long run. Writes `VERDICT: PASS` or `BLOCK` | Changes code |
| Fixer | `needs-fix` | Conflicts, failed CI, findings: a test that fails first, then the fix, one push | Loosens a test or a check |
| Merger | `review-pass` | Runs a script that looks again at everything, and merges that exact commit or says why not | Overrules the script |
| Deploy watcher | every merge | Watches production for 15 minutes. If it got worse, opens the revert | Merges it |
| Release watcher | every hour | Installs each new release as a user would, and reports what is broken | Releases |
| PostHog fixes | every hour | The worst new production error: a test that repeats it, and a fix | Guesses at a cause |
| Gardener | every hour | Turns a mistake that keeps coming back into a check | Opens more than one pull request a run |
| Scoreboard | every morning | One message to the maintainer: what waits for them, what is stuck, what is off target | Changes anything |
| Inbox watcher | off, until its mailbox label is there | Turns alert mails into issues on the board | Reads any other mail |

## The scripts

What the agents do the same way every time is a script in `tools/factory/`, with its tests beside it. `--help` says how to
use it. `cargo xtask check` holds this table to what is there.

| Script | Who uses it | When |
| --- | --- | --- |
| `brief.py` | Every agent that works on one issue or pull request, and anybody who wants to know how one stands | First, in place of asking GitHub for its labels, "Done when", verdicts, findings, checks, conflicts and who else changes the same files |
| `claim.py` | Every agent that a label starts, except the reviewer when `needs-qa` starts it beside QA: an item has one claim, and there it is QA's. That reviewer neither claims nor moves | Before it begins, to claim the issue or pull request (`mine`, or stop), and as the last thing it does, to move it to its next label |
| `gates.sh` | Builder, fixer | When CI's answer has to be repeated here, in the background, and not before each push (decision 0250): it installs the tools the gates need, runs every gate the change reaches (`cargo xtask affected`), and says only what failed, why, and what repeats it |
| `merge.py` | The merger | On each pull request it claimed: `--act` to merge the commit it looked at or hand it on, `--to-fixer "why"` when it cannot repair it. Its last line says what to do next |
| `pictures.py` | QA tester | When a change has something to look at: it makes the page of the before and after pictures, and lists the files to publish. The pictures lie in a folder outside the repository |
| `stack.sh` | Builder, fixer, QA tester, and anybody who uses a change by hand | When the real programs are needed, in the background: `up` takes a machine to a running stack (`tools/e2e/`) and says when it is ready, `up --keep-data` puts the checkout's programs on the data that is there, as a migration is tested, `down` stops it |
| `restart.py` | A workflow, `factory-restarts.yml`, whenever a CI run ends. No agent | An agent did not come: see below. By hand without `--act` it only says what it would do. It needs `claim.py` beside it |
| `usage.py` | A hook at the end of every run. Every agent whose session has more than one repository | There no hook runs, so it is the last command of all, after the next label: see below. It records how many tokens the run used (decision 0249) |

Run them from `main`, whatever branch you are on. A branch may hold an older script, or a change to one that nobody
reviewed, and all agents must claim by the same rules for a claim to hold. Each script is one file, so a copy is enough:

```sh
git fetch -q origin main && dir=$(mktemp -d) && git show origin/main:tools/factory/claim.py > "$dir/claim.py"
FACTORY_ACCOUNT=<the account the factory acts as> python3 "$dir/claim.py" --help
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

A label starts its agent once, and that start can be lost, or late: agents have waited 35 minutes for their machine. So
whenever a CI run ends, `restart.py` looks at every open pull request as it is. One that has `needs-qa`, `needs-fix` or
`review-pass` for an hour, and that no agent claimed since, gets that label taken off and put on again, and so every hour
until one comes (decisions 0255 and 0260). With no CI run, only GitHub's schedule starts it, which comes hours late or not
at all, or you: `gh api -X POST repos/Weftsh/weft/actions/workflows/factory-restarts.yml/dispatches -f ref=main`.

- **It leaves alone**: a draft, a pull request from a fork or with `hold`, one with a line that begins `Waits for #N` (in its
  text, or in a comment by one of us) while #N is open, a label somebody else took off, and everything during `stop-all`.
- **After three tries in a row** that started nobody, the open issue "Pull requests whose next agent does not start" names
  it, with `needs-lundin`. There is one such issue for all of them. The tries go on.
- **To start an agent again yourself**, or from the coordinator: `claim.py REPO LABEL NUMBER --to LABEL`, the same label
  twice. It holds the lock the script looks for, and says `taken` when the label was put on or claimed in the last ten
  minutes. Taking a label off and putting it on by hand holds no lock.
- **A second start does no harm**: `claim.py` tells the agent that comes second `taken`. The reviewer that `needs-qa` starts
  beside QA claims nothing, so a second one of those reads the change once more.

## Limits

- **Five pull requests.** While five or more are open and ready, nothing new is built: those are fixed and merged first.
- One issue is built at a time for now, three pull requests are fixed, four are tested.
- Three verdicts that end in BLOCK: the fixer stops mending one finding at a time and changes the approach. Six: the plan
  was wrong. The issue goes back to the planner, and the pull request is closed as replaced by it.
- Two hours at one label (three at `building`) with nothing to show: it is started once more. After that an issue is
  `needs-lundin`, and a pull request gets a new fixer, which goes on from the last one's comment.
- An issue with `Blocked by #N` on a line of its own waits until that one is closed.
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
- A change to the rules, the checks or the pipeline needs the reviewer's `Architecture: sound`: what made it necessary, what
  it lets through that was refused before, whether it keeps the layers, and whether we would still want it in two years.
  `tools/factory-check.sh` holds the list: `CLAUDE.md`, `REVIEW.md`, `docs/working/`, `architecture.json`, `xtask/`, `.github/`, the
  scripts in `tools/`, `tools/lib/`, `tools/factory/` and `tools/walk/` (not its areas and recordings), and what configures a
  linter, a test run or the toolchain.

## What holds it

GitHub asks every pull request to `main` for `gates`, `signed` and `factory` (decision 0242). `factory` is green when
`review-pass` is on and both verdicts pass the newest commit, with `Architecture: sound` where that is asked. A verdict on
an earlier commit counts while all that came after it are merges of a commit `main` has been at, each exactly what git
makes of its two parents. Only `CHANGELOG.md`, `skills/weft/reference.md` and `docs/openapi.json` may differ, because CI
compares them. `merge.py` holds that rule for the check and the merger both (decision 0256). What cannot be found out does
not count, and a pull request with a data migration needs both verdicts on its newest commit.

The merger asks for more than that: green CI and no conflict. A revert that undoes exactly the newest merge, and nothing
in the database, needs no verdicts. Any other revert does: it starts at `needs-qa`.

## What the maintainer does

- **Start work**: an issue on the board with the PRD, or a link to it, and the label `prd`. Building starts by itself.
- **Pick a design**: answer A, B or C and what to change, then `plan-approved`.
- **Answer `needs-lundin`**: on an issue, answer and put back the label it had. On a stranger's pull request, read it, and
  let it in with `needs-qa` or close it.
- **Stop everything**: `stop-all` on any open issue.

## Changing the factory

What an agent is told is in its routine, not in this repository. Who changes a routine changes its row here in the same
sitting. A new agent gets a label or a time of its own, a row here, and no job that another one has.
