# 0141: A deploy is told what its commit says and who made it

Date: 2026-12-08. Status: accepted.

## Question

Decisions 0138 to 0140 gave builds and apps the variables Vercel gives a deployment, but for what the commit says of
itself. Vercel gives `VERCEL_GIT_COMMIT_MESSAGE` and `VERCEL_GIT_COMMIT_AUTHOR_NAME` at build and run time, and people
read the message in their Ignored Build Step to skip a deploy (Vercel's community answer for skipping a build on a
commit: <https://community.vercel.com/t/is-there-a-way-to-skip-a-build-on-a-commit/8446>). Where does Weft find them,
and what does it give?

## What Vercel does

Its list of system variables
(<https://vercel.com/docs/environment-variables/system-environment-variables>) gives both at build and run time:
`VERCEL_GIT_COMMIT_MESSAGE`, "the message attached to the commit the deployment was triggered by", truncated past
2048 bytes, and `VERCEL_GIT_COMMIT_AUTHOR_NAME`, the name of the commit's author. Its copies under a framework's prefix
(decision 0140) include every `VERCEL_GIT_` variable, these two among them.

## Decision

The commit is read where it is: once a build's server has fetched it, and before anything runs in its checkout, the
git adapter asks git for the commit's whole message and its author's name as the commit holds them (`git log -1
--no-mailmap`, so a repository's `.mailmap` renames nobody). That works for every deploy of a commit (a push, `weft
deploy`, a change to a variable that deploys again), with no new field on the wire or in the control plane's store. The
`Source` port says it beside the commit (`Fetched`); a folder uploaded to deploy has no commit and says nothing.

Both are whatever whoever made the commit wrote, so each is held as `weft_domain::CommitNote` holds it: trailing space
gone (as GitHub gives a message), every NUL dropped (no environment variable can carry one), and cut at the last whole
character within 2048 bytes, Vercel's limit for the message, which Weft holds an author's name to as well. A note read
back from a file is held the same way.

The `ignoreCommand`, the install, build and release commands, the running app, its crons' commands and `weft run` see
both, with the rest of decision 0139's variables; a framework's build sees their prefixed copies (decision 0140). A
build kept in the team's bucket keeps the note in its archive's `weft.json`, beside the commit, and a build waiting to
be kept keeps it in its note, so a server that takes the build from the bucket, or a build server's prebuild, tells its
app the same.

## Consequences

- An `ignoreCommand` such as `echo "$VERCEL_GIT_COMMIT_MESSAGE" | grep -qF '[skip deploy]'` skips the push that asks.
- The message is text anyone who can push wrote. It goes only into environment variables, never into a command line or
  a log line of Weft's own, and is not a secret, so no log hides it; a project's own variable of the same name wins,
  as every one does (decision 0138).
- An archive made by an agent from before this decision has no note, and its app is told neither variable; an older
  agent that takes a newer archive ignores the note.
- What Vercel also gives from GitHub alone (`VERCEL_GIT_COMMIT_AUTHOR_LOGIN`, `VERCEL_GIT_PULL_REQUEST_ID`,
  `VERCEL_GIT_REPO_ID`) is the next gap: git does not know them, and the control plane would have to keep them per
  deploy.
