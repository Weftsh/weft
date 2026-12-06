# 0045: Private repositories through Weft's GitHub App, one installation per team

Date: 2026-12-03. Status: accepted.

## Question

Servers cloned repositories anonymously, so only public ones could be deployed. The PRD has a team install
Weft's GitHub App on the repositories it chooses, and Weft clone them, private ones included. Who may link an
installation to a team, how does a server get to read a repository without holding a credential that reads
more, and what does a push the App delivers deploy, when every team's projects can name any repository?

## Decision

- **The operator registers one GitHub App** and gives the control plane its id, its name and its private key
  (`WEFT_GITHUB_APP_ID`, `WEFT_GITHUB_APP_SLUG`, `WEFT_GITHUB_APP_KEY`, a PEM file's path). The App asks for
  `contents: read` and `metadata: read` and nothing else (and, from decision 0092, `pull_requests: write`, for the
  comment on each pull request), and sends `push`, `pull_request` and `installation`
  events to the same webhook as before, signed with the same secret (`WEFT_GITHUB_WEBHOOK_SECRET`). Its Setup URL
  is the control plane's `/v1/github/installed`, with "Redirect on update" on, so an admin who adds repositories
  later comes back through it too.
- **An installation belongs to one team** (`InstallationStore`, insert-if-absent). Finishing an install on GitHub
  sends the browser to the Setup URL, which sends it through GitHub sign-in again, with the installation's id
  kept beside the sign-in's state. Once GitHub says who signed in, the installation is linked to the team they act
  for (their first team, or one of their own under open sign-up), and only if it is on their own account or on an
  organisation GitHub says they are an admin of (`weft_domain::may_link`, from `/user/memberships/orgs`). Someone
  on no team links nothing. They are signed in either way; a refused link says why on its page. An installation
  already linked to another team stays there, and the page says how to move it: uninstall on GitHub and install
  again.
- **A server gets a token for one repository at a time.** When a server claims a build, the control plane looks
  for an installation of the claiming project's own team on the repository's owner, and asks GitHub for a token
  that reads that repository's contents alone, good for an hour. It goes with the job (`Work::Build`'s `token`,
  redacted from `Debug`), and the agent hands it to git in its environment (`GIT_CONFIG_COUNT`, an
  `http.extraHeader` for github.com), never on a command line and never in `.git/config`. No installation, or
  GitHub not answering, means an anonymous clone, as before, with a line in the build log that says why.
- **The adapter checks what GitHub gave.** GitHub names repositories in a token request without their owner, and
  finds them in the installation's own account, so a token asked for `globex/secret` from acme's installation
  would read `acme/secret`. The adapter keeps a token only if GitHub's answer lists exactly the repository asked
  for, and gives any other back at once.
- **A push the App delivers deploys only the installing team's projects.** A delivery that names an installation
  is matched to its team; one that names none (a repository webhook) deploys every project on the repository,
  as before. An `installation` event `deleted` unlinks the installation.
- **`github.repositories`** (`weft github repos`, the dashboard, MCP) lists what the team's installations cover,
  with the link to install the App on more.

## Why

- A token per repository per build is the least a server can hold: a server that is taken over reads one
  repository for at most an hour, never the installation's others, and never another team's.
- Linking by a fresh sign-in, rather than by the installation id in the Setup URL alone, because anyone can type
  that URL with any id: it proves nothing about who installed what.
- The admin role is read at sign-in and not kept on the session: it is needed only to link, and a role GitHub
  takes away should not linger in Weft.
- No TLA+ model: the only write two requests can race on is linking, one insert-if-absent, and the store's
  contract holds that a second link never moves an installation.

## Consequences

- Every team's private repositories can be deployed once an admin installs the App; public ones still need
  nothing.
- A project whose repository the team's App does not cover still clones anonymously, so it keeps working while
  public and fails, with a clear line in its build log, once private.
- The control plane holds the App's private key: it is read from a file at start and never logged.
