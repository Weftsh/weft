# 0249: What a run of the factory used is counted from its transcripts, by a hook

Date: 2026-12-23. Status: accepted.

## Question

The scorecard is to show the tokens of a day and of each merged pull request. A run's transcripts hold them, and are gone
with its machine. What is recorded, by whom, and where, when this repository and its logs are public?

## Decision

`tools/factory/usage.py` counts, and hooks in `.claude/settings.json` run it when a turn of the session ends (`Stop`) or is
broken off by an error of the API (`StopFailure`).

- **Only in the factory.** Both `CLAUDE_CODE_REMOTE=true` and `FACTORY_ACCOUNT` are set. Otherwise nothing is started,
  printed, written or asked: a contributor's session is never recorded.
- **Only numbers, ids and names of models.** What does not look like one is `not known`. A message about a fault never
  quotes GitHub or a transcript.
- **A count that is missing is `not known`**, for that model as a whole, and never 0. Lines that could not be read are
  counted in `damaged_lines`: the other counts may then be too low.
- **An answer counts once**, by its message id, with the counts of its last line. It has a line for each of its parts, and
  an agent's transcript can repeat what its session said.
- **Role**: only from a first message that starts "You are the <role>", with an agent of the table in
  `docs/working/factory.md`. A test holds the script's list to that table.
- **Worked on** is a list: what triggered the run, what `claim.py` answered `mine` for, each pull request it opened. One
  that cannot be told from another in what a command printed is left out. Tokens are not split among them.
- **Where**: `FACTORY_USAGE_REPO=owner/name`, one file for each session, `usage/<session>.json`. Without it the line is
  only printed. GitHub is asked before each write whether the repository is private. If it is not, or GitHub does not
  say, nothing is written.
- **The session is the cloud's** (`CLAUDE_CODE_REMOTE_SESSION_ID`), so one that is woken replaces its record. A lost
  transcript does not wipe one: without any turn to count nothing is written, and a record that starts earlier or has
  more turns is left as it is. The turns since are then missing from it, which the script says.
- **It never fails a run.** It ends with 0 whatever happens, and stops trying to write after 28 seconds.
- **From `main`**, as every script of the factory: a branch may hold an older one. The hook fetches `main` first, for 10
  seconds at most, because the checkout of a run can lack it. If that fails, the `main` that is there is used.
- **No file of the branch runs in it.** `python3 -I` does not look for modules in the checkout, and the fetch runs no git
  hooks. Otherwise a `json.py` at the root of a branch would run by itself at the end of a turn.

## With a second repository no hook runs

Claude Code starts such a session in the folder above the clones and reads no hooks from any of them
(<https://code.claude.com/docs/en/settings#settings-in-cloud-sessions>). Seen on 23 December 2026 in a real run too: a
hook put into this repository's settings did not run for a command or for the end of an agent. Those roles run the script
as their last command (`docs/working/factory.md`).

With this repository alone that page says the hooks are read. No run has shown it yet, because it cannot be tried before
the hook is on `main`. The first run after the merge that has `FACTORY_ACCOUNT` shows it.

## Not chosen

- **`SessionEnd`** instead of `Stop`: nothing promises that it runs before a cloud machine is taken away. `Stop` writes more
  often, to the same file.
- **Money**: prices change, and the counts are what lasts.
- **A comment on the pull request**: it is public.
