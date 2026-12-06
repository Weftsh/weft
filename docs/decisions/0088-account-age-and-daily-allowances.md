# 0088: Hosted abuse controls: a GitHub account old enough, and how much a team adds in a day

Date: 2026-12-06. Status: accepted.

## Question

The PRD's "Abuse controls (hosted)": "Free subdomains attract phishing: reputation checks on new apps, a report link,
and takedown that removes our DNS records within minutes. Card required for the hosted plan; rate limits on servers
and apps per account; GitHub account age minimum." And under "Avoid": "Our free tier must be designed around abuse
controls, metering and freeze from day one, not added after." Decision 0087 settled the card: no team without a plan
builds past its first live app or holds more than two servers. What does the account age minimum hold back, how are
servers and apps rate-limited, and what does each person see?

## Decision

- **Off unless the operator turns each on, in the public crates.** As with billing (decision 0087), these are
  settings of a hosted control plane, not ee/ crates: `WEFT_SIGN_UP_MIN_ACCOUNT_DAYS`, `WEFT_PROJECTS_PER_DAY` and
  `WEFT_SERVERS_PER_DAY`, each a whole number of at least 1. A self-hosted control plane sets none, and then nothing
  here is checked. The control plane refuses to start with a value it cannot read, or with
  `WEFT_SIGN_UP_MIN_ACCOUNT_DAYS` on a control plane closed to sign-up, where no team is ever made for anyone.
- **A team of one's own is for a GitHub account old enough.** On a control plane open to sign-up (decision 0041)
  with `WEFT_SIGN_UP_MIN_ACCOUNT_DAYS`, someone on no team gets a team of their own only once their GitHub account is
  that many days old. GitHub says when the account was made (`created_at` on `/user`) as they sign in, and the session
  keeps it. Someone younger is signed in, on no team, and told why and when: "monalisa's GitHub account is 3 days
  old: a team of your own here needs one at least 30 days old, in 27 days. A member of a team can add you now with
  `weft members add monalisa`." The dashboard shows it where it shows anyone on no team, and `weft login` prints it.
  A member a team added is never held back: the team vouched for them. Where the account's age is not known (a
  personal token whose person has since been removed from every team, a session from before this), no team is made
  until they sign in with GitHub again. The age is a fact about the account that does not change while requests
  race, so `specs/tla/SignUp.tla` holds as it stands: its accounts are the ones old enough.
- **A daily allowance of projects and servers per team.** `WEFT_PROJECTS_PER_DAY` is how many projects a team may add
  in any 24 hours: by `projects.create` (the CLI, MCP and the dashboard's New project), or `import.vercel` making one.
  `WEFT_SERVERS_PER_DAY` is how many servers: connected over SSH (`servers.connect`) or made in a cloud account
  (`servers.create`). The count is of what was added in the last 24 hours, not of what is there, so removing a project
  or a server gives nothing back. One past the allowance is refused with HTTP 429 and the new code `rate_limited`, which
  the CLI exits with as 9: "This team has added 10 projects in the last 24 hours, as many as this control plane
  allows in a day: the next can be added in 3 hours." The autoscaler is not counted: it adds servers only in the team's
  own cloud account, held to the limit a person set on it, with what that costs a month beside it (decision 0073).
- **Taken under a lock, given back when nothing was added.** A new port, `AllowanceStore`, takes one of a team's
  allowance for projects or servers: under a lock for the team and the kind (an advisory lock in Postgres, the fake's
  mutex) it counts what the team took of that kind in the 24 hours before now and, under the allowance, writes one
  more, answering its id; at the allowance, it answers when the oldest of them leaves the day. The request then adds
  the project or server, and gives the slot back (`give_back`) when that is refused after all: a name taken, a
  repository that does not parse, a host Weft cannot reach. A control plane that stops between the two leaves a slot
  taken that added nothing, for a day: on the side of the allowance. Two control planes adding at once never pass it:
  `specs/tla/Allowance.tla`, whose must-fail configs are a count and a write in two steps, and a count of what is
  there now. Migration 0052 adds the table, and the column that keeps when a session's GitHub account was made.
- **Billing first.** A third server without a plan is refused with 402 before the allowance is looked at (decision
  0087), so a refusal for want of a card never spends a slot.

## Why

- An account made yesterday is how a phishing kit arrives in bulk: GitHub's own spam controls take days to reach
  new accounts, and an age floor costs a real developer nothing but, at most, a wait or a teammate's invitation.
- A count of what was added, not of what is there, is what makes a rate a rate: a count of projects that exist lets
  a team make, remove and make again without end, which is the pattern of a takedown dodged by moving to a new name.
- Every refusal says how long to wait, because a person who knows the next is three hours away does not retry every
  second, and an agent reads the same words.

## Consequences

- `weft-domain` gains the allowance's kinds and refusal (`allowance`) and the account age check (`sign_up`);
  `GitHubUser` carries when the account was made, which the GitHub adapter reads and the stand-in
  (`tools/e2e/github.mjs`) answers.
- `crates/ports` gains `AllowanceStore`, with a fake, a contract suite in `crates/testkit` and a Postgres adapter.
- `weft_contracts::ErrorCode` gains `RateLimited` (429, exit code 9); README and the agent skill list it.
- Reputation checks on new apps, the report link and the takedown that removes DNS records are the next decision.
