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
  again (it could not fetch or check the release, or the release would not start: below), or not calling in at all
  for 10 minutes after it took it. One unhealthy server halts the rollout, with what that server said.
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
- **Going back.** Once a rollout is halted, every server that took it is told to go back, and points `current` at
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

- **It asks for a release alone.** An agent that cannot read its table says why in a claim (`routes_unread`), every 20
  seconds; one that cannot write it down, or whose control plane fails, asks for nothing, as a release would not help. It is answered with an update or with nothing: no job, as it could put no build live. It is no heartbeat, so the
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
