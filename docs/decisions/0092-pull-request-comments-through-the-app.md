# 0092: Each team's installation of the GitHub App comments on its pull requests

Date: 2026-12-06. Status: accepted.

## Question

The PRD promises that a push to a branch "comments the link and a smoke-test screenshot on the PR". Decision 0032
comments with one token the operator gives (`WEFT_GITHUB_TOKEN`), and left "a GitHub App for the hosted product"
for later. On the hosted product, a team's pull requests got a comment only if the operator's own token could write
to that team's repositories, which it never can for a customer's private repositories. Decision 0045 has every team
install Weft's GitHub App to have its private repositories cloned. How do the team's pull requests get their
comment, with no token of the operator's in a customer's repositories?

## Decision

- **The App asks for "Pull requests: Read and write" too**, beside "Contents: read" and "Metadata: read".
  GitHub takes a pull request's comments on its issue-comment endpoints, and those, like listing a repository's
  pull requests, need only that permission.
- **The comment is written with a token for one repository.** When a project's comment is brought up to date
  (decision 0032's moments), the control plane looks for an installation of the project's own team on the
  repository's owner, as a build's clone does (decision 0045), and asks GitHub for a token that writes that
  repository's pull requests alone (`GitHubApp::comment_token`, `{"pull_requests": "write"}`), good for an hour.
  The adapter keeps it only if GitHub's answer lists exactly that repository, and gives any other back at once. The
  token lives for the one update, in the control plane's memory: it is never stored, logged or sent to a server.
- **The code host acts for whoever holds the token** (`PullRequests::holding`): the same adapter, the same upsert
  by marker, with the installation's token. GitHub shows the comment as the App's bot.
- **The operator's token is the fallback.** A project whose team has no installation on the repository's owner is
  commented with `WEFT_GITHUB_TOKEN` when the operator gave one, and gets no comment otherwise. So does a project
  whose installation GitHub will not give such a token for, such as one whose owner has not yet accepted the new
  permission; the control plane logs why.
- **A token that writes pull requests reads no code**, and a token a build clones with writes nothing: each is
  asked for with its one permission.

## Why

- A team that installed the App has already chosen which of its repositories Weft may touch. Asking it to hand
  over a token as well, or the operator to hold one that writes to every customer's repositories, would be both
  more work and more reach than the App's own installation gives.
- A token per repository per update is the least the control plane can hold, the same rule as builds' clones.
- No TLA+ model: nothing new acts at once. Two updates racing to add a first comment can still add two, as
  decision 0032 says, whichever token writes them.

## Consequences

- Hosted teams' pull requests get the comment and the smoke-test screenshot once the App is installed, with no
  `WEFT_GITHUB_TOKEN`.
- Operators who registered the App before this must add "Pull requests: Read and write" to it on GitHub, and each
  installation's owner must accept the new permission; until they do, their pull requests are commented with the
  operator's token, if there is one.
- After the switch, the comment the operator's token wrote before stays as it was, and the App writes its own: the
  App may not edit another's comment. Later updates edit the App's.
- One more request to GitHub for each comment update (the token), at the moments decision 0032 lists.

## Changed 21 December 2026: the operator's token speaks for the operator's own team alone

A project names its repository, and a name is no proof that its team has a say in it. The operator's own token is for
the teams the operator answers for, which on a control plane open to everyone (`WEFT_OPEN_SIGN_UP=1`) is not every team.

- With sign-up open, the operator's token comments for the first team alone, the operator's own. Every other team's
  comments come from its own installation of the App or not at all, and the log says so once.
- Where only people the operator adds may act, nothing changes: every team there is the operator's.
- The token is held by a type of its own (`OperatorsToken` in `bins/control-plane/src/pull_requests.rs`), which gives
  it out only for a team it may speak for, so no other path can take it.
