# 0142: A deploy is told GitHub's ids for its repository, its author and its pull request

Date: 2026-12-08. Status: accepted.

## Question

Decision 0141 gave builds and apps what a commit says of itself, which git knows. Vercel also gives three variables only
GitHub knows: `VERCEL_GIT_REPO_ID`, `VERCEL_GIT_COMMIT_AUTHOR_LOGIN` and `VERCEL_GIT_PULL_REQUEST_ID`. Where does Weft
find them, where does it keep them, and what does it give when it does not know them?

## What Vercel does

Its list of system variables (<https://vercel.com/docs/environment-variables/system-environment-variables>) gives all
three at build and run time: `VERCEL_GIT_REPO_ID`, "the ID of the repository the deployment is triggered from"
(`117716146`), `VERCEL_GIT_COMMIT_AUTHOR_LOGIN`, the username of the commit's author (`timmytriangle`), and
`VERCEL_GIT_PULL_REQUEST_ID`, the pull request the deployment was triggered by (`23`), "an empty string" for a
deployment made on a branch before a pull request is. A framework's build sees their copies under its prefix
(<https://vercel.com/docs/environment-variables/framework-environment-variables>, decision 0140), as it sees every
`VERCEL_GIT_` variable.

## Decision

GitHub says them when it delivers a push, and the control plane keeps what it said on the revision the push makes:

- the repository's id, `repository.id`;
- the login of the commit's author, `head_commit.author.username`, which GitHub gives when it knows the commit's email
  as an account's, and only when it has a login's shape (letters, digits and hyphens, with GitHub's `[bot]` suffix for
  an App's commits); none otherwise;
- the pull request open from the pushed branch (the newest, when several are open from it to different bases), asked
  of GitHub once as the push is taken, by whoever comments on the pull requests of a project it reaches (the team's
  installation of Weft's GitHub App, or else the operator's token: decision 0092), within five seconds. With nobody to
  ask, or no answer in time, none is known and the push still deploys.

A deploy made otherwise keeps what GitHub said of the same commit: a change to a variable, which deploys again what each
environment runs (decision 0109), and a deploy of a commit by hand, take the ids of the branch's newest revision of
that commit that has them. Any other deploy (a branch's tip by hand, or a commit no push of that branch said) takes the
repository's id alone, from the project's newest revision that has one, since its author and pull request are not
known. A project no push has reached has none, and neither does a deploy from a folder, which has no commit. A rebuild,
and a build made ahead on a build server, are the same revision, so they keep them.

The control plane hands them to the server with the build (`github` in the claim's work, absent from a control plane
from before), and the `ignoreCommand`, the build, the running app, its crons and `weft run` see `VERCEL_GIT_REPO_ID` and
`VERCEL_GIT_COMMIT_AUTHOR_LOGIN` when known, and `VERCEL_GIT_PULL_REQUEST_ID` with them: the number, or empty where no
pull request is known, as Vercel gives it for a branch with none. A build whose deploy GitHub said nothing of sees none
of the three, as it sees no commit it does not have (decisions 0138, 0139).

## Consequences

- An `ignoreCommand` can build pull requests alone (`[ -z "$VERCEL_GIT_PULL_REQUEST_ID" ]`), and an app can link to its
  pull request or its author's profile, as on Vercel.
- The push's webhook answers after one more call to GitHub, made once for the push whatever projects it reaches, and
  within five seconds, well inside the ten GitHub waits for an answer.
- The ids live in a new column of revisions (migration 0061), added and never required: a revision from before has
  none.
- The login is text GitHub gives, checked against its shape; the ids are numbers. All three go only into environment
  variables, never into a command line, and none is a secret.
