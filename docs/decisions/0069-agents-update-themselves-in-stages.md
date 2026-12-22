# 0069. Agents update themselves, in stages, with a kill switch

Date: 2026-12-04. Status: accepted; where the signing key is kept, and how the hosted control plane is built, changed by decision 0215.

## Question

The PRD: the agent "runs jobs: build, run, freeze, restore, certs, self-update"; the security posture asks for
"signed staged agent updates with a kill switch"; the models table lists the "agent update rollout", whose claims
are that "a bad release never passes its current rollout stage; the kill switch halts every stage; every agent can
return to its previous version". `crates/domain/src/rollout.rs` and `specs/tla/AgentUpdate.tla` had the stages and
nothing used them: a server ran the release it was installed with until someone installed it again. What moves a
server to a new release, how does it know the release is Weft's, which servers go first, how does one go back, and
what halts it all?

## Decision

- **The release a control plane's servers run is the one it names** (`WEFT_RELEASE_VERSION`, its own version by
  default, as the install script already uses: decision 0060). When its agents run another version, the control
  plane moves them to it through a rollout: one at a time per control plane, started when it sees the version it
  names is not the one its last rollout moved to. Nothing moves a release by itself: a self-hosted control plane
  pins one version, as the PRD's table says, and moving it is a change of that setting, made in stages. The hosted
  control plane is moved the same way.
- **Stages**: the canary (1% of the servers the rollout moves, at least one), then early (10%, at least one), then
  all. Which servers fall in which stage is fixed by a hash of each server's id, so the same servers go first each
  time. The servers a rollout moves are those that called in within the last ten minutes on another version and
  said they can update themselves (below), with those that took it; a server installed on the new version is not
  moved, and neither is one that has gone quiet. A stage moves on once every server it reaches has taken the
  release and reported healthy, and never while one has not: the canary's health alone never passes the early
  stage (`NoStageSkipped` in the model, which caught the first version doing that).
- **Which agents update themselves.** An agent says so in every claim when it was built with Weft's release key
  and runs from the releases folder; the control plane keeps it with the server. Only those are moved. An agent
  that cannot (built from source, or installed before this release) keeps its version, and `weft agents rollout`
  lists it as needing to be installed again, so one such server never stalls or halts a rollout for the rest.
- **Healthy** is the new agent calling in on the new version, which it does once it has started, read its settings
  and reached the control plane. **Unhealthy** is a server that took the release calling in on its old version
  again (the release was not Weft's, or would not start: below), or not calling in at all
  for 10 minutes after it took it; one that could not get the release is neither, and asks again (changed 22 December
  2026, below). One unhealthy server halts the rollout for its team, and those of several teams for
  everyone, with what the first of them said (changed 21 December 2026, below).
- **Signed by Weft.** A release holds `SHA256SUMS.sig`, an Ed25519 signature over `SHA256SUMS`, made by the release
  workflow with Weft's release key (the repository's `WEFT_RELEASE_SIGNING_KEY` secret; the workflow refuses to
  publish without it). The agent is built with the public half (`WEFT_RELEASE_PUBLIC_KEY` at compile time) and takes a
  release only if the signature checks against it and the archive's SHA-256 is the one `SHA256SUMS` lists. The key
  never comes from the control plane, so a control plane, or a mirror, that is not Weft's cannot hand a server a
  binary of its own. An agent built without the key (a build from source) takes no update and says so: it is
  updated by installing it again.
- **On the server**, releases live in `/var/lib/weft/releases/<version>/` (the agent and the router), beside two
  links, `current` and `previous`; systemd starts `current`. Taking a release, the agent downloads and checks it,
  unpacks it beside the others, marks the release on trial, points `previous` at what `current` was and `current` at
  the new one, and exits; systemd starts the new agent, and the apps keep serving through the change, as on
  every agent restart (decision 0034). Before every start, a script the install put in place counts the starts of a
  release on trial; after three that did not end the trial, it points `current` back at `previous`, so a release
  that will not start goes back by itself, without the new binary's help. The new agent ends the trial once it has
  called in; one that runs but cannot call in for five minutes goes back by itself. (Changed 21 December 2026: the
  trial is noted, and on the disk, before `current` moves, where it was noted after: a release made current on a disk
  too full for the note was on no trial, and nothing took it back. A trial of a release that is not `current`, left
  by the power going between the two, counts for nothing and is dropped.)
  (Changed 21 December 2026: the install lays a release out here as the weft user, handed the two programs open by
  root, since the folder is that user's and what stands in it is whatever it last put there. No script of Weft's acts
  below `/var/lib/weft` as root but to remove a name that stands straight in it, which `cargo xtask check` holds
  (`xtask/src/security/root_scripts.rs`).)
  (Changed 22 December 2026: an install stops the agent while it lays its release out, and starts it again however it ends:
  a full disk, a folder in the way, or the connection it came over cut. Where one of those came between, the server was
  left with no agent until somebody looked. An agent its operator had stopped stays stopped, and none runs where the
  apps' ports cannot be closed (decision 0076). What the agent starts from is replaced whole: its program, its settings,
  the script before each of its starts, the firewall's rules with a server's lockdown in the same file, and the units.
  Each is written beside the one it replaces and moved into its place (`whole` in
  `crates/application/src/install_whole.rs`, the same in `install/self-host.sh`), so a disk that fills leaves the one
  that was there. `cargo xtask check` refuses a script that stops a service with nothing to start it again should it
  fail, and one that sends output straight into a file under `/etc` or `/usr` (`xtask/src/security/root_scripts.rs`).)
- **Going back.** Once a rollout is halted, every server it is halted for that took it is told to go back, and points `current` at
  `previous` and exits. Every server that took a release has the one before it on disk, so every server can go back.
- **The kill switch** is `weft agents halt` (`agents.halt`): no server takes the release from then on, and those
  that did go back. `weft agents rollout` (`agents.rollout`) says what the current rollout moves to, its stage, and
  each server that took it with how it went. Both are the operator's, with the control plane's own token
  (`Guard::Operator`), because a rollout spans every team's servers. A halted rollout stays halted; naming another
  version starts a new one.
- **More than one control plane** may hear agents at once. The rollout is kept in the store and changed only by
  compare-and-set, and a server is told to take the release only once the rollout records it as having taken it, so
  a halt or an unhealthy report written by another control plane is never lost to a stale advance.
  `specs/tla/AgentUpdate.tla` models two control planes, a server told to take it while its answer is on its way,
  and a server that never calls in again.

## Changed 21 December 2026: a server decides for its own team alone

"One unhealthy server halts the rollout" was written about releases that break, and never about whose word it was. On a
control plane others sign up to, every team's servers take the same rollout, and what a server says of itself (its
version, that it can update itself, that it went back) is all the control plane knows. So one server, whosever it was and
however long after the release, decided for every team: one that died at the wrong moment sent them all back to the
release before, a security fix undone with it, until the operator named another version.

- **Its own team.** Servers that took the release belong to teams (`Taken.team`). One unhealthy server holds the
  release back from its own team: that team's servers that took it go back and its others do not take it. Where a
  control plane has one team that is every server there is, so a self-hosted Weft keeps the rule above whole, and
  `weft agents rollout` still says it is halted and why.
- **Everyone.** The rollout halts for every team once servers of at least two teams were unhealthy and those teams are at
  least a quarter of the teams that took it. While it is held back from a team, the next servers in order take that
  team's place in the stage, so a release that starts nowhere is tried by one server of a second team, and halts in
  its canary as before. A quarter, not two teams alone, because across thousands of servers two will die of something
  else in the minutes a rollout takes.
- **Finished.** Once every stage is reached and nobody has taken the release for an hour (`QUIET_SECONDS`), the rollout has
  finished (`Rollout.finished_at`). A server that takes it later, away until then, goes back alone if it fails, whatever
  its team; only the kill switch halts a finished rollout.
- **No server is waited for longer than that hour** either: one a stage reaches that calls in and never asks for work, so
  is never told to take the release, gives its place to whichever server asks next. An agent that says it updates
  itself and not which version it runs is not moved at all.
- **The operator's own team's servers go first**, before the order above, when it has any: they are the ones whose word
  the operator can trust, and the first to meet a bad release should be theirs.

The same day, a control plane's own absence stopped counting against anyone. Stopped or cut off for five minutes during a
rollout, it came back to servers that had gone back for want of an answer, and after ten to servers it had not heard:
it read both as a bad release, halted, and sent every server back from one that was good.

- **Silence is counted while there is somebody to call.** Each control plane keeps, for as long as it runs, since when
  claims have come to it with no gap over a minute (`Listening`): a server's ten minutes to call in start there when that
  is after it took the release.
- **A server that went back because no claim was answered** says so (`WentBack.unanswered`). When the control plane was
  away after that server took the release, it is offered it again, once; the second time it counts, because on a control
  plane with one server nobody else's calls tell a release that cannot reach it from a control plane that was not there.
  While other servers' claims were coming, it is a release that cannot call in, and is held back at once as before. An
  agent from before this says it in words alone and is read as it was.
- **No stage is passed by whoever calls first** once the control plane is back: for its first ten minutes, every server
  that called at any time since the rollout started is one the stage waits for.

What is left: a rollout that has not finished still halts on several teams' word, since that is what a release bad for
everyone looks like, and stays halted until another release is named. `weft agents rollout` shows at once whose word it
was (`held_back`, and each server's team). `specs/tla/AgentUpdateTeamsMC.tla` holds the rest: `OneTeamDecidesForItself` and
`FinishedStays`, with the rule before as its must-fail; `AgentUpdateAwayMC.tla` holds `AwayIsNobodysFault` the same way.

## Consequences

- Servers installed before this release start `/usr/local/bin/weft-agent`, which the agent cannot replace (it runs
  as the `weft` user): they are moved by running the install script again, once, which lays out the releases folder.
- A server keeps two releases, `current` and `previous`: taking one removes the rest. The script before each start
  (`/usr/local/lib/weft/agent-trial`) never holds a start back, and systemd never stops restarting the agent
  (`StartLimitIntervalSec=0`), so a release that dies at once is gone back from rather than left stopped.
- The router's binary is moved with the agent's, and the running router follows it within seconds, handing its
  listening sockets to the new release's router so nobody is refused (decision 0115).
- A stage moves on as soon as its servers are healthy, with no time to soak. A release that breaks something the
  agent does not notice by calling in (an app that no longer starts, say) gets past the canary; the agent's own
  checks can grow.
- Until the release workflow has the signing key, releases cannot be published: the maintainer adds
  `WEFT_RELEASE_SIGNING_KEY` (an Ed25519 private key, PEM) as a secret and `WEFT_RELEASE_PUBLIC_KEY` (its raw public
  key, hex) as a variable.

## Changed 21 December 2026: a server that cannot read its routing table is still told

An agent read its team's routing table before it claimed, and an unread table ended the turn. A table holding one value
an older release does not know, or one larger than it would read, so stopped every claim its server made, and an update is
told of only in a claim's answer: the release that reads the table could reach none of the servers that needed it, short of
installing each again by hand.

- **It asks for a release alone.** An agent that cannot take its table says why in a claim (`routes_unread`), every 20
  seconds. It is answered with an update or with nothing: no job, as it could put no build live. It is no heartbeat, so the
  server reads offline as before, its team is told, nothing new is placed there, and its apps serve on by the last table.
  The control plane logs each one with why.
- **A release on trial does not ask**, and goes back after five minutes without an answered claim, as above: a release that
  cannot read its table is what the trial is there to find.
- **One new word costs what it is about.** A route's environment, a part in a move, a kind of work and an update that a
  release does not know read as unknown, not as an unreadable message: the route goes on as its host had it, or is not
  served; the app being moved neither runs nor serves there; the work fails at once and says to update the agent.
  `cargo xtask check` refuses an enum in these messages that has no such reading (`xtask/src/security/unknown_words.rs`).
- **A build that asks what its agent does not know is not handed to it.** An agent reads past a field it has never heard
  of: one before 0.1.2 built a project without its Dockerfile path, found nothing to build, and served the source as
  files. The claim compares what the build asks with the agent's release (`crates/contracts/src/work_needs.rs`), and fails
  the build naming both. A field added to a build does not compile until its line there says what an older agent makes of
  it; one added from now on that changes what is built comes with a flag in the agent's hello, as runs did (0083).

## Changed 22 December 2026: a release that could not be fetched is asked for again

A server that could not get the release counted as one that could not run it. The releases' host answering an error for a
minute, or a release named before all of its files were there, held a good release back from the team whose server asked
first, or halted it for everyone, and it stayed so until another was named: nothing asks again for a release that was
judged.

- **Only a release that came counts.** Held against it as before: a whole list of its sums that Weft's signature does not
  cover, the same when looked at again at once, past any cache; sums or an archive Weft signed with nothing in them for
  this server; and a release that ran and did not call in. Held against nobody: a host that is not reached or answers an
  error; a page, a part of a list or another release's in the place of its sums; something that is no signature in the
  signature's place; a list and a signature that do not match and are not the same the second time; an archive that does
  not match its signed sums; and a disk that would not hold it (`NotMoved` in `bins/agent/src/release_check.rs`). None of
  it is run either way: a server runs only what Weft signed.
- **The server asks again by itself**, a minute later, then after twice as long each time, half an hour at most. Until
  then its claims say which release and why (`WentBack.unfetched`); it is told of it again in the first claim that does
  not.
- **To the rollout it is a server that has not taken the release** (`Health::Unfetched`), and nobody waits for what comes
  of its asking again, which may go on for ever and is for that server alone to say. A stage waits for a server it told
  until it says that it could not get the release, ten minutes at most. From then on, until that server has it, what its
  team's servers try, again or for the first time, holds back that team's others and no other team's
  (`Rollout::took_it`). An hour with nobody else taking the release, and others stand in for those the stage reaches; it
  is over once as many run it and an hour more has passed. So a server that never gets the release costs the others what
  one that never asks for work does, and at most ten minutes more, however often it asks and whatever it means by it.
- **Told again, its ten minutes to call in start again** (`Health::Retaking`), and silence after them counts as it does for
  any. `weft agents rollout` shows what it met the last time (`unfetched`) until it says how it went.
- **After the releases' host was away for long**, when every team has a server that could not get the release, they
  still take it one after another: nobody stands in while anybody's server is trying it, or, where another team's never
  stop trying, within an hour of a server of the same team being told (`Rollout::stands_in`).
- **A slow host is said to be one.** All of a release has nine minutes to arrive, where each file had ten: the server's
  word reaches the control plane before its ten minutes are up. A host that takes 30 seconds to be reached, or to begin
  an answer, is given up.

`specs/tla/AgentUpdateFetch.tla` holds it over the same servers and stages, the server asking again whether or not it can
get the release by then: `FetchIsNobodysFault`, with the rule before as its must-fail, and `ReachesAllThatCanFetch`,
whose must-fail waits for a server again each time it is told again: one that never gets the release kept it from
everybody. What is left: every team can hold a stage for the ten minutes its first server is given, once; an agent from before this does not say which of the two
it was, so what it could not fetch counts as it did until it has moved once; and a release none of whose files ever
arrive halts nothing by itself, as no server has run it: `weft agents rollout` says what each met.
