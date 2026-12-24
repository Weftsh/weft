# 0024: Placing apps on servers

Date: 2026-12-02. Status: accepted.

## Question

The PRD: "The scheduler places each app on a server by label and free memory; one app runs on one server in
v1." Until now any agent could claim any build, and every server was sent every route, so a second server
would build apps it then did not serve, or serve routes for builds it did not have. Autoscaling needs a pool
of servers that apps are placed on. When is an app placed, where, and what follows from it?

## Decision

- **An app is a project's production, or its previews.** All of a project's previews go to one server, apart
  from production, so a preview server can be labelled for them later.
- **Placed when it is first built, by the server that asks.** When an agent asks for work, every app with a
  build waiting is placed already or placed now: `weft_domain::place` picks the online server with the most
  free memory (memory its agent reports, less what the apps already placed there set aside: 512 MB for
  production, 256 MB for previews, until apps say what they need). If that is the server asking, it records
  the placement with a compare-and-set (`ServerStore::place`: insert if absent, return what is there) and
  then claims only builds of apps placed on it, by whichever placement won. `specs/tla/Placement.tla` models
  agents racing for one app with loads that change between their reads; a plain write instead of the
  compare-and-set lets one app be built on two servers, and the model's `must-fail` config keeps that version.
- **Placed where its build runs, and only there.** A build whose server went quiet waits for that server, as
  the PRD says deploys to an offline server do; another server does not take it over, because the app runs
  where it is built. The job queue's claim takes an eligibility predicate (the queue still knows nothing of
  placement), and the Postgres claim reads what waits without locking it, then locks one job it may take and
  checks it again, so a server never holds locks on another's jobs.
- **Routes follow placement.** An agent asks for `/v1/agent/routes?server=<id>` and gets the routes of the apps
  placed on its server, and of apps placed nowhere (deployed before placement existed, so an upgrade drops
  nothing). Custom domains follow production.
- **What placement sees is shown.** Agents report their memory with every call (`/proc/meminfo`, or
  `WEFT_MEMORY_MB` to offer apps less than the whole server); `weft servers list` shows each server's memory,
  what its apps set aside, and the apps placed on it. A server that cannot tell its memory is taken to have
  room, and apps spread over such servers by what is placed on them.
- **Labels say what a server takes**: production apps go only on `prod` servers, previews only on `preview`
  ones (`build` is read once builds can run apart from the app). A server takes every label until the team
  sets them with `weft servers label <id> prod,preview`, so one server does everything, as before; only those
  three are labels, so a typo is refused rather than leaving apps nowhere to go. Labels change where new apps
  go, never where placed ones are.

## What this leaves for later

- Builds on a `build` server whose output the serving server takes from the bucket. Built in decision 0094.
- Moving an app: the autoscaler's drain, which rebuilds or restores it on another server. A placement is never
  changed by a race between agents; it changes only by a move, which gets its own model.
- What an app really needs (its cgroup limit), reported after its build, in place of the defaults; a static
  site sets aside nothing.
- Pointing DNS at the server an app is placed on (managed DNS in the hosted version).

## Changed 23 December 2026: a placed app may move to even servers out

A placement, once made, stayed until its server was drained, was busy (decision 0093) or failed (decision 0177). An app may
now also move from a full server to an emptier one that takes its kind (decision 0246). Labels still say only where an app
may go, and never move one that is placed.

## Changed 23 December 2026: a new app goes to a server that is not at work

A new app went to the server with the most free memory, however long that one was building. Decision 0247 has it go to a
server that is not at work first, and has a claim place one new app at most.

## Changed 23 December 2026: an app gets the memory its project says

"512 MB for production, 256 MB for previews, until apps say what they need": a project is to say it, from 128 MB up. Decision
0257 has the choices, and how the figure changes while an app is deployed or moved (`specs/tla/AppMemory.tla`).
