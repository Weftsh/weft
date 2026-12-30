# 0069. Agents update themselves, in stages, with a kill switch

Date: 2026-12-04. Status: accepted; a stage lasts an hour since 23 December 2026 (below); where the signing key is kept, and how the hosted control plane is built, changed by decision 0215.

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
  control plane is moved the same way, by a pull request that changes one line (decision 0245).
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
  for 10 minutes after it took it. One unhealthy server halts the rollout for its team, and those of several teams for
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
  by the power going between the two, counts for nothing and is dropped. Changed 30 December 2026: a trial that is
  there and cannot be read counts for `current`, its starts from none, in the script as in the agent: taken for none,
  a release that will not start was never taken back. Both have a test
  `a_trial_that_cannot_be_read_is_one_of_the_release_that_is_current`.)
  (Changed 21 December 2026: the install lays a release out here as the weft user, handed the two programs open by
  root, since the folder is that user's and what stands in it is whatever it last put there. No script of Weft's acts
  below `/var/lib/weft` as root but to remove a name that stands straight in it, which `cargo xtask check` holds
  (`xtask/src/security/root_scripts.rs`).)
- **Going back.** Once a rollout is halted, every server it is halted for that took it is told to go back, and points `current` at
  `previous` and exits. Every server that took a release has the one before it on disk, so every server can go back.
- **The kill switch** is `weft agents halt` (`agents.halt`): no server takes the release from then on, and those
  that did go back. `weft agents rollout` (`agents.rollout`) says what the current rollout moves to, its stage, and
  each server that took it with how it went. Both are the operator's, with the control plane's own token
  (`Guard::Operator`), because a rollout spans every team's servers. A halted rollout stays halted; naming another
  version starts a new one, and naming the halted one again after that starts it afresh (changed 22 December 2026,
  below).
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
everyone looks like, and what a server says of itself is all there is to go by. On a control plane others sign up to,
two teams can so stop a release that is good, while few teams have taken it. Every server then stays on the release it
ran before until the operator has read who said what (`weft agents rollout`: `held_back`, each server's team and its
words) and starts the release again. `specs/tla/AgentUpdateTeamsMC.tla` holds the rest: `OneTeamDecidesForItself` and
`FinishedStays`, with the rule before as its must-fail; `AgentUpdateAwayMC.tla` holds `AwayIsNobodysFault` the same way. A server
that cannot fetch the release because its host is down still counts: it says why in words, and `weft agents rollout`
shows them.

## Changed 22 December 2026: a release that was halted can be started again

A halted release could be moved on from and never tried again. The control plane kept the new release's rollout only when
some server had to move to it, and after a halt every server is back on the release before, so naming that one left the
halted rollout in the store, where naming the halted release again found it. The only way on was a release under another
number, though the one that was halted may have been good.

- **Naming a release puts its rollout in the store**, whoever has to move to it, in place of the one there. So the
  operator names the release before (`WEFT_RELEASE_VERSION`, or the self-host script run with it), and once a server has
  called in, names the halted one again: it starts from its canary, with nothing held against it. The same starts a
  release again that a single team's server held back. `weft agents halt` and `weft agents rollout` say so when a
  release is halted.
- **Starting a control plane that names the halted release does not.** It starts again after a crash, a reboot or a
  change of any other setting, and none of those is the operator's word that the halt is over.
- **Of several control planes, the one that named its release last decides.** While one replaces another the two name
  different releases for a moment. A control plane knows once its release has been in the store (`Listening.named`), so
  another release found there was named after its own: it then hears claims, answers them and presses the kill switch
  for that one, whatever it names itself. Before, each put its own back in turn, and one that still named the halted
  release would now have started it again. A control plane started again names its release again. A control plane from before this
  rule (0.1.11 and earlier) still puts its own back, and a new one beside it takes that for a release named after its own:
  where several run, stop the old ones before the first new one starts, or restart the new ones once the old are gone.

`specs/tla/AgentRelease.tla` models control planes naming releases in any order and at once, the kill switch pressed
between any two steps: `NamedLastWins`, `NamedAgainStartsAfresh` and `HaltStands`, with the rule before and a control plane
that does not give way as its must-fails.

## Changed 23 December 2026: a stage lasts an hour

A stage moved on the moment its servers called in, so a release was on every server minutes after the canary took it, and
nobody had time to see that something was wrong.

- **Each server runs the release for an hour before more do** (`SOAK_SECONDS`), counted from its first call on it
  (`Taken.healthy_at`). A stage moves on once that hour is over for every server it waits for. With 20 servers the
  second takes the release an hour after the first called in, and the rest an hour after the second did; with up to ten,
  all the others go an hour after the first. While any server is in its hour, none beyond the stage takes the release.
- **The quiet hour begins as the last of those ends** (`QUIET_SECONDS`), where it counted from the last take: that one
  would be over first, since a server calls in after it took the release. So a server that never asks for work gives its
  place up an hour after the others' hours are over, or an hour after the start where nobody took the release.
- **The last stage lasts an hour too before the rollout has finished** (`Rollout.stage_at`). It can begin in a quiet hour:
  when the control planes were away, or others stood in for a server that never asks. The first server to take the
  release there would otherwise have finished the rollout, and those that failed after it would have halted nothing. Nor
  has a rollout finished while a server that took the release has yet to say how it went.
- **Going back waits for nothing**: a halt, or one unhealthy server for its own team, holds in the middle of the hour.
- **`weft agents rollout` says what a stage waits for**: servers that do not run the release yet, or the hour of those that
  do, with the minutes left. There is no way to skip the hour.
- **A rollout under way as this came** goes on: a healthy server with no time kept, or one from the rollout before, counts
  from when it took the release.

A server that goes silent after its first call on the release still counts as healthy, as before, and its hour ends like
any other. `specs/tla/AgentUpdateClaims.tla` holds the rule: `EachStageLastsItsHour`, `NobodyBeyondInTheHour`,
`NotFinishedInTheHour` and `LastStageLastsAnHour`, with a stage that does not wait, a quiet hour that counts from the last
take, and a rollout that finishes as its last stage begins as the must-fails.

## Changed 24 December 2026: a server that says the release broke its apps goes back

The hour gave time to see that something is wrong, and nothing to say it with: a release that calls in and breaks the
apps of a server passed every stage unless a person halted it.

- **A claim may say that apps are silent** (`AgentHello.apps_silent`): the release, and the projects whose apps answered
  before the server took it and no longer do. Said of the release rolled out, by a healthy server that runs it, within
  that server's hour, it makes the server unhealthy. After the hour, of another release, or with no project named, it
  changes nothing. A renewal of a job may carry it, and it is not read there.
- **While the rollout is under way, the rest follows as for a server that went back by itself**: its team's servers go
  back and are not offered the release again, and servers of several teams halt it for everyone, by the same shares.
- **In a finished rollout that server alone goes back.** One that went back by itself runs the release before already;
  this one still runs the new one, so it is told at every claim until it does not. It is told from a server that took the
  release late and was not heard for ten minutes, which is told nothing when it calls after all, by its first call on the
  release (`Taken.healthy_at`), which only this one has.
- **Its hour ends no sooner for it**: the quiet hour begins when that server's own would have ended.
- **The server's team is told once, and which apps** (`TellsOfRollout`): an entry in its activity log, mailed at once to
  its confirmed addresses, for each server that turns unhealthy for its apps. It says that the server goes back, and
  the team's other servers with it where they do, and names at most five apps. The rollout's change and the word are
  written in one step, so said again at later claims, or to two control planes at once, it tells nobody again, and a word
  that cannot be written leaves the server to say so again. A release started again after a halt is a rollout of its own.
- **A server is not trusted with the ids it sends.** They are looked up among the projects of the team its key belongs to
  and nowhere else, as it turns unhealthy and not at every claim. Any other id is a number, to its team as well. Where the
  names cannot be read the server goes back all the same, and its team reads the number alone.
- **The operator reads how many apps, never which** (`weft agents rollout`, the control plane's log): a number, and never
  a name. Whose apps they are is their team's to know. A team is not told here of a server that went back by itself, or
  that did not call in.

What is left: a server that stops calling, or a control plane that is away, for the rest of the server's hour. Nobody hears
then that its apps are silent, and it counts as healthy, as before. What a server says of itself is still all there is to go by, so it can say so untruly, which does no more than to say
untruly that it went back.

`specs/tla/AgentUpdateAppsMC.tla` has releases that run and break the apps of some servers or all: `BrokenNeverPassesCanary`
and `LateGoesBack`, with an hour that is waited and nobody listened to, and a finished rollout that sends nobody back, as
the must-fails. `specs/tla/RolloutTold.tla` has two control planes hear the same server: its team is told once and truly, and
always, with a word written after the save, and one written whether or not the save took, as the must-fails.

## Changed 25 December 2026: the agent says which apps a release broke

- **Before it changes anything**, an agent told to take a release asks each app it serves for `GET /` through the router
  beside it, and notes those that answer, on disk with the release's version (`bins/agent/src/after_release.rs`). Any status
  below 500 answers, a redirect or a refusal too; 500 or above, or nothing within 5 seconds, does not. It asks 8 at a time
  and for 30 seconds in all: an app there was no time for is not noted, and a note that cannot be written holds no release
  up.
- **After it**, from the first call answered on the release, it asks the noted apps again once a minute for an hour. One that
  has answered no look for ten minutes is said in every call until it answers again or the hour is over. The hour and the
  ten minutes are kept in the note, so no restart begins them again, and an app is said only at a look it did not answer:
  never because time passed while nobody looked. Then the note goes, as it does when the server goes back.
- **It asks as the uptime check does** (decision 0055), so it wakes no app and keeps none awake, with the server's own key,
  which passes sign-in and the firewall and goes to the router beside it alone.
- **In doubt it says nothing**, since a wrong word sends a team's servers back from a good release. Never counted: an app that
  did not answer before; one asleep before, or at any look after, though it may be broken by the time it wakes; one deployed
  again, moving, removed, made private or stopped for filling the disk since; and every app of a server with no note, because
  the agent before could not make one or Weft was installed by hand.
- **What is not seen**: certificates and whatever else goes wrong before a request reaches the router, as the agent asks beside
  it without TLS; private projects, whose apps answer no visitor; workers, crons and background jobs; an app that answers
  below 500 and is wrong; one whose page the router keeps, for as long as it serves that page; and the first release that has
  this, which an agent without it takes. And one thing seen wrongly: an app that did not answer the last look before
  its server was switched off for ten minutes, nor the first look after, is said though it was looked at twice.

## Consequences

- Servers installed before this release start `/usr/local/bin/weft-agent`, which the agent cannot replace (it runs
  as the `weft` user): they are moved by running the install script again, once, which lays out the releases folder.
- A server keeps two releases, `current` and `previous`: taking one removes the rest. The script before each start
  (`/usr/local/lib/weft/agent-trial`) never holds a start back, and systemd never stops restarting the agent
  (`StartLimitIntervalSec=0`), so a release that dies at once is gone back from rather than left stopped.
- The router's binary is moved with the agent's, and the running router follows it within seconds, handing its
  listening sockets to the new release's router so nobody is refused (decision 0115).
- A stage moves on once its servers have run the release for an hour (changed 23 December 2026, above). What no agent
  says in that hour (what is not seen, under 25 December 2026) still gets past the canary unless somebody sees it and halts
  the rollout.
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

## Changed 29 December 2026: a release behind a proxy's own certificate

An agent behind a proxy that shows a certificate of its own could fetch no release, though `SSL_CERT_FILE` named that
proxy's authority and its builds' downloads trusted it: only Mozilla's roots counted for a release, so the server kept
its old one and the rollout halted.

- **Where Mozilla's roots do not hold the certificate, those in `SSL_CERT_FILE` are tried**, by the agent and the runtime
  service. Mozilla's stay first, as a bundle may lack GitHub's root: no server that moves without it is stopped by it.
- **One line in `/etc/weft/agent.env` is for both.** The runtime service reads that line there itself, at each release,
  unless its own unit sets `SSL_CERT_FILE`: a release never rewrites a unit, so one added to the unit would reach no server
  already installed, and the whole file as its environment would give root's service the agent's token. The file is
  root's to write, so the weft user cannot name another. An install keeps the line.
- **A file that cannot be read** still keeps the agent from starting, as its builds' downloads trust it alone; the
  agent's log names it. The runtime service goes on, and says so when a release needs it.
- **The agent's calls to the control plane** carry no signature of Weft's to be checked by, so whom to trust there is a
  decision of its own: 2001, by which they go by the same file.
- **Nothing more is trusted.** Weft's signature is checked on whatever arrives, as before, by the key compiled in: where
  a release comes from was never what made it Weft's.
- Held by `takes_a_release_behind_a_certificate_that_the_named_roots_hold`, in `releases_tests.rs` and
  `runtime_update_tests.rs` of `bins/agent`, and by the walk's area `installs`.
