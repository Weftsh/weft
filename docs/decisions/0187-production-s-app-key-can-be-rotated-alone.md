# 0187: Production's app key can be rotated alone

Date: 2026-12-12. Status: accepted.

## Question

Every build and app is given a key of its own, `WEFT_TOKEN` (decision 0057), and production's key queues the project's
background jobs and keeps its files in the team's bucket (0058). The key is a signature over the team, project and
environment, the same for every build, checked with no lookup, so it changes only when `WEFT_SECRET_KEY` does, and that
changes every key of every team (0176). A key that leaked (printed in a build log, committed, read from a server) could
not be stopped alone (threat model, gap 3). How is it stopped, and how does the app get a new one?

## Decision

- **Production's key carries a generation.** The control plane keeps one for each project's production, 0 until its
  key is first rotated. A key of generation 0 is written as it always was, `wak1.<team>.<project>.<environment>.<sig>`,
  so every key in service keeps working and a control plane of the release before still reads the keys this one hands
  out until someone rotates one. From the first rotation it is `wak2.<team>.<project>.production.<generation>.<sig>`,
  the generation inside what is signed.
- **`weft app-key rotate <project>`** moves the generation on, and from that answer the control plane refuses every
  production key older than it (401, saying the key was rotated and the app gets its new one with its next deploy). It
  then deploys production again, as a change to production's variables does (decision 0109: the newest deploy of its
  branch, or the one it serves while rolled back), so the new revision is given the new key and the app holds it once
  that deploy is live. Meanwhile production keeps serving visitors; only its own calls to Weft's API (jobs and files)
  are refused. Rotating is held as changing production's variables is: an agent token that reaches previews alone may
  not. It is an operation in the contract, so the API and MCP have it, and the dashboard's Settings tab has a button
  for it behind a typed confirm. It is in the activity log.
- **`weft app-key show <project>`** says how many times the key was rotated, by whom and when last, and whether the
  revision production serves holds the key now in use or an older one.
- **A revision keeps the key it was first given.** A revision may be built more than once: on a server that lacks it,
  on a server a busy production spreads to (0178). Each build reads the project's generation, records it for the
  revision unless the revision records one already, and is given the recorded one, so every copy of a revision holds
  the same key. A background job is delivered with the key production's revision records, which is the one its app
  holds, so a job queued before a rotation still reaches the app that holds the old key until the new deploy is live.
  If each build recorded the generation it read, a revision rebuilt after a rotation would hold the new key beside a
  copy holding the old, and a job delivered with either would be refused by the other (`specs/tla/AppKeys.tla`:
  `AppKeysMC.must-fail-overwrite.cfg` breaks).
- **Previews' keys are not rotated.** A preview's key does nothing (0057, 0058): every operation refuses it.

## Why

A key that is a signature alone cannot be taken back without a list of what to refuse, and the smallest such list is
one number per project, read with the project on every call an app makes (a few a minute for most apps, against the
many reads of a routing table). Deploying production again is how a variable reaches a running app already (0109), and
an app that is handed a new key at run time, outside its build, would need a way in for the control plane that apps
do not have. A rotation that deployed nothing would leave production holding a key that is refused until someone
deploys (`AppKeysMC.must-fail-noredeploy.cfg` breaks).

## What this leaves for later

- A rotation that keeps the old key working until the new deploy is live, for rotating on a schedule rather than after
  a leak: today the old key is refused at once.
- A production rolled back to a revision built before a rotation serves an app whose key is refused; `weft app-key
  show` says so, and deploying production again ends it.
- ~~A project removed and made again under the same name in the same team starts at generation 0, so keys of the first
  one work for the second until its key is rotated.~~ Changed 21 December 2026: rotating did not end it either, since
  generation 1 of the second is generation 1 of the first. Deleting a project keeps the generation past its last key, and a
  new project of its team and name starts there, so `weft app-key show` says its key was rotated by the deletion. A project
  deleted by a release before this one left nothing to start past. The in-memory store, which keeps nothing past its
  process, does not. Keys never cross teams.
