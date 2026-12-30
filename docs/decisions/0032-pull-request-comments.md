# 0032: A comment on each pull request saying where its preview is

Date: 2026-12-02. Status: accepted.

## Question

The PRD's branch preview ends with "bot comments the link and a smoke-test screenshot on the PR", and its
acceptance list says "A push to a branch creates a protected preview and comments on the PR". Pushes deploy
(0007), but nothing told the pull request. What comments, with what credential, and when?

## Decision

- **A port, `PullRequests`**: the open pull requests of a branch, and `upsert_comment`, which leaves exactly one
  comment holding a marker on a pull request (it edits the platform's earlier one, or adds it). The adapter is
  GitHub's REST API (`weft-adapter-github`); a fake stands in for tests, and both pass one contract, the
  adapter against a stand-in GitHub that, like GitHub, lets a token edit only its own comments.
- **One comment per project and pull request**, marked `<!-- weft:preview <project> -->`, so a repository that
  builds several projects gets one comment for each, and a comment that quotes the marker is never edited.
  It says the branch, the preview URL, how the newest deployment stands (building, ready, or failed with the
  first line of why), and the deployment and commit; and that the preview opens for people who may see the
  project.
- **It is brought up to date** when a push deploys the branch, when a pull request is opened, reopened, made
  ready or pushed to (GitHub's `pull_request` event on the same webhook), and when a build of the branch
  finishes. Each update runs on the side: a slow or refusing GitHub changes nothing a deploy does, and is
  logged. A pull request from a fork gets none, as a fork's pushes deploy nothing.
- **The credential is a token the operator gives**, `WEFT_GITHUB_TOKEN`: a fine-grained token with "Pull
  requests: write" on the team's repositories (or a classic one with `repo`). Without it nothing is commented.
  The webhook now needs the "Pull requests" event besides "Pushes".

## Why

- Editing one comment rather than adding one per push is what people expect from a deploy bot, and it is what
  keeps a busy pull request readable.
- Finding the comment by its marker each time needs no table of comment ids, so several control-plane
  instances and a restart need nothing shared. GitHub offers no compare-and-set on comments: two updates at the
  same moment for a pull request with no comment yet can both add one. That costs a second comment, which later
  updates leave alone (they edit the first), and no model was written for it.
- Two updates may also overtake each other, and GitHub keep the older one's words. Whoever wrote reads the deployment
  again and writes until it has not changed (24 December 2026, #724; decision 0084, `specs/tla/PreviewComment.tla`).

## What this leaves for later

- **The smoke-test screenshot**: it needs a browser beside the build on the server; the comment says where the
  preview is until then.
- **A GitHub App** for the hosted product, so teams install it rather than hand over a token, with installation
  tokens per repository. The port stays; the adapter gains a way to get its token. Done in decision 0092: each
  team's installation comments with a token for one repository, and `WEFT_GITHUB_TOKEN` is the fallback.
- Comments on pull requests in GitLab or Bitbucket: other adapters of the same port.

## Changed 21 December 2026: words from outside are never markup, and the marker names the project

The comment was made with `format!`, so a branch's name, a build's failure and what the server said of a preview were
read as Markdown, in the name of Weft's bot. And the marker held a project's name, which two teams may share, so one team's update could edit
the other's comment on a repository both build.

- **A comment is a `Markdown`** (`crates/domain/src/markdown.rs`), made only from words written in Weft's code, links
  to addresses Weft made, and code spans of everything else. A code span is one line, 500 characters at most, fenced
  by more backticks than it holds. A table is written by `Markdown::table` alone, which escapes a `|` in a cell so that
  none ends early, and nowhere else, where the backslash would show. Property tests read what comes out as GitHub does.
- **The marker holds the project's id**: `<!-- weft:preview <project> <id> -->`. A comment made before is taken over
  once, by the first project of that name to bring its own up to date. The release before looks for the old marker and
  finds no comment under the new one: a control plane still on it during a rollout, or gone back to it, adds a second
  comment to a pull request it brings up to date. This release then edits the first it finds, and the other stays as it
  was last written until someone deletes it. Taken as it is: it is one stale comment on a pull request open across the
  change, and looking for more to delete would ask GitHub to remove what a person may have quoted.

## Changed 30 December 2026: an address is given only where something answers

A push that the project's rules skip (decision 0068) was told beside the preview's address, also on a branch where nothing
was ever deployed (#2512).

- **Newest skipped, nothing before it answers** (`Revision::answers_for_its_branch`): the comment says that it was skipped
  and why, and that there is no preview. No address, nobody who may open it, no screenshot; a private project's address in
  its networks goes the same way.
- **Newest skipped, an earlier one answers**: the address stays, and the comment names the deployment it leads to.
- A first build that waits, is under way or failed is told with its address as before: it is where the preview will be.
- Both are read in one look and compared together when the comment has been written, so an earlier one removed meanwhile
  does not leave its address behind (`specs/tla/PreviewComment.tla`).
