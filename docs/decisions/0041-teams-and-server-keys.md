# 0041: Many teams on one control plane, and a key for every server

Date: 2026-12-02. Status: accepted.

## Question

The PRD's hosted control plane is "Sign in with GitHub, connect a server, pick a repo, get a URL" for anyone.
It keeps "accounts, teams, servers, projects" and charges "per connected server" (Hosted, Billing). Until now
a control plane served one team (decision 0013): the operator's token and every member acted for
`team_default`, and every agent used one shared `WEFT_AGENT_TOKEN`, which the install script and the cloud
servers' first-boot script wrote onto each server.

With one team that was enough. With many, it is not. Any server holding the shared token could claim any
build, with its code and its variables, and read every project's routes. The PRD says routine work flows
over "the agent's outbound mTLS connection", which is an identity per server. How do teams come to exist,
what does a team own, and how does an agent prove which server, and which team, it is?

## Decision

- **A server's agent has a key of its own.** It names the team and the server, signed by the control plane
  with HMAC-SHA256 under a key derived from `WEFT_SECRET_KEY` for this one purpose:
  `wsa1.<team>.<server>.<signature>`. The install script (`weft servers install`, `install-script`) and a
  cloud server's first-boot script carry it in place of the shared token. Checking it is a signature check,
  with no lookup, so every agent call stays as cheap as before. The same script fetched twice carries the
  same key.
- **An agent with a server's key acts as that server and no other.** A claim, renewal, report, log or
  routing request that names another server is refused with `403`. A key with any character changed, or
  signed under another secret, is `401`. Its team is the key's team: the projects it may rebuild and the
  routes it is sent are that team's.
- **`WEFT_AGENT_TOKEN` stays, as the operator's own**: an agent the operator starts by hand (on the control
  plane's machine, or as `docs/e2e.md` does) acts for the first team and names its server, as before. It is
  never written onto a server, so on a hosted control plane it need not be set at all. Agents are on
  whenever the control plane runs; servers it installed or created call in with their own keys.
- **A team is a customer**: one person, or one company's organisation, which brings its own servers. A
  self-hosted control plane usually has one; the hosted one has many. GitHub's organisations and teams are
  something else: who may open a project's previews (decision 0019).
- **A team owns its members, tokens, projects, servers, cloud accounts and activity log.** Each is read and
  written under the team of whoever calls: a member's team for a session or a personal or agent token, the
  first team for the operator's token, the key's team for an agent. No server is ever shared between teams:
  an app is placed only on its own team's servers, and the autoscaler adds and removes servers only in its
  team's own cloud accounts, for that team's apps.
- **A project's name is unique on the platform, not only in its team.** A name is the project's free
  address (`shop.weft.app`, and its previews on the previews domain), so two teams cannot both have `shop`:
  the second is told the name is taken. What serves an address (preview sign-in, a custom domain) and what
  names a repository (GitHub's push and pull request webhooks) finds the project whatever its team; nothing
  that lists or changes a project does.
- **A person acts for the first team they joined**: `weft login` issues a token for that team, and the team is
  kept on the token, so removing them from it stops the token on its next request. Choosing among several
  teams comes with the dashboard.
- **Open sign-up.** On a control plane started with `WEFT_OPEN_SIGN_UP=1` (the hosted one), someone who
  signs in with GitHub and is in no team gets a team of their own, named for their login, as its first
  member. Two sign-ins at once make one team. Without it (self-host's default) only people a member adds
  may sign in, as before. The team's id is `team_gh_<login>`: the same for every request that signs someone
  up, so requests at once add them to one team, and under a prefix no other team has (a GitHub user called
  `default` does not join `team_default`). Sign-up happens on any request that finds someone signed in on no
  team, not only at GitHub's callback, so someone removed from every team gets theirs back on their next
  request rather than being stuck on none for the rest of their session (`specs/tla/SignUp.tla`).

The first step, the server keys, lands first: until each server has a key of its own, a second team would
share the first team's builds. The second, the team of each request, follows: every token carries its team,
and members, tokens, projects and everything under a project are read and written for it. Open sign-up, and
servers, clouds and the activity log kept per team follow, each a change of its own, under this decision.
The third, servers and their SSH connections, is done: each is its team's, listed, labelled and installed
only by it, and an app is placed only on its own team's servers, however much room another team's have
(`specs/tla/Placement.tla`: placing across teams lets one team's apps fill another's servers and starve its
builds, `must-fail-teamless`). A server's record keeps the team it first called in for; an agent of another
team naming it is refused. The fourth, cloud accounts and the activity log, is done too: a team connects one
account per provider, its sealed token opens only for that team and provider, and the autoscaler looks at
each team's pool on its own, weighing only that team's waiting apps and writing in that team's log
(`specs/tla/ServerLifecycle.tla`: a pass for one team that settles and destroys another's servers forgets a
machine still billed, `must-fail-crossteam`). The fifth, open sign-up, is done too
(`specs/features/sign-up.feature`, `specs/tla/SignUp.tla`), so every step of this decision has landed.

Changed 21 December 2026 (decision 0219): a member is a GitHub account's number, and `team_gh_<login>` is the team of
the first account to come under the login alone. It is founded once. Another account that comes under the login later,
and someone a co-member has removed from it, gets a team with an id of its own instead. The last member of a team
sign-up made is not removed, as nobody could act for it again. And where anyone may sign up, someone a member adds is
asked, and on the team once they have said yes to it: until they have joined it or started one of their own, they act
for no team. What someone on no team does is nobody's: a sign-in that got none was counted, and its referral credited,
as the operator's first team.

## Consequences

- A key is not revoked on its own. A cloud server that is destroyed takes its key with it, and a retired
  server is placed nothing. Rotating every key means a new `WEFT_SECRET_KEY`, and every server installed again. (Since
  decision 0176, a new `WEFT_SECRET_KEY` comes in three restarts of the control plane, each server handed its new key
  as it calls in, none installed again.) A key for one server that can be rotated alone comes with the mTLS connection the PRD asks for, whose client
  certificate carries the same two names.
- A control plane that keeps nothing (no database, no `WEFT_SECRET_KEY`) signs under a key of its own life,
  so its servers' keys stop working when it restarts, as everything else it kept does.
