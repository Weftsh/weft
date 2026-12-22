# 0083: One-off commands

Date: 2026-12-05. Status: accepted.

## Question

The PRD's "Lessons from Heroku" promise "cli run <cmd> in a sandbox with the app's env, metered as build minutes":
a migration, a seed script or a one-time fix, run against an app as it is deployed. Nothing ran a command for a
person but a build. Where does a run happen, with what, how often, and how does its output and outcome get back?

## Decision

- **`weft run <project> <command>`** (`runs.create`, MCP `run_command`) runs a shell command against production's
  deployment, or the one `--deployment` names, and follows it (`runs.get`, MCP `get_run`): what it prints, then how
  it ended. The CLI exits with the command's own exit code, so a script can branch on it; a run that never ran to
  its end (its time limit, a server that went quiet) exits 7, as anything unavailable does, saying why. `--detach`
  starts it and says its id, for `weft runs get`. The command is one argument, as `sh -c` takes it: quoted, so the
  CLI's own options after it stay the CLI's.
- **On the server that runs the app**, in a copy of the deployment's build: a job in the agents' queue (`JobKind::Run`)
  for that server alone, the one whose placement the app has, as a rebuild is for one server (decision 0036). Only an
  agent that says it takes runs (`runs` in its hello) is handed one; an older agent would read it as a build.
- **In a sandbox**: a container made as a build command's is (decision 0062), seeing the system's programs read-only
  and a throwaway copy of the deployment's build read-write, nothing else of the server; held to the limits and the
  time limit a build is held to; the copy is removed when it ends. What it changes on disk is gone with it; what it
  changes in a database stays, which is what a run is for. (Changed 21 December 2026: the agent makes the copy itself,
  by descriptors and never through a link, where it ran `cp -a`: the app may be running in the build as it is copied.)
- **An app built from its Dockerfile** (decision 0077) runs the command in its image, as `docker run --entrypoint sh`
  would: in a throwaway copy of the image's filesystem, which is the container's whole root (none of the server's
  programs, folders or settings), by the image's own `/bin/sh`, in the image's working directory, with the image's
  variables under the app's (the app's win where both name one) and a `PATH` where the image sets none; still as
  `nobody`, on the server's network as a build is, with the server's resolver read-only. An image with no `/bin/sh` (a
  distroless or `scratch` image) cannot run one, and the run fails saying so.
- **With the app's env**: the variables the app runs with, as its server kept them when it was built (not the
  project's as they are now), and the server's public identity key; no `PORT`, since a run serves nothing.
- **Tried once.** A build that loses its server is tried again elsewhere; a command is not, since running a migration
  twice is worse than not at all. Its job allows one attempt: an agent that goes quiet while it runs fails it, saying
  the server stopped responding, and nothing runs it again (`specs/tla/RunOnceMC.cfg`: never two servers at work on
  one run; a build's three attempts must break that). It fails once its lease has run out, as soon as anything reads
  it (`runs.get`) or any server asks for work, whichever comes first: a pool whose one server went quiet makes no
  claim, and the person following the run would otherwise wait on it for ever.
- **Its output** is sent as the build's is (decision 0053), redacted with the app's variables, as the process
  `run:<id>` in the project's log stream, where `weft logs` shows it too; `runs.get` reads the run's own lines after
  a given one, out of that stream, and says where to read from next, past the other processes' lines it passed
  over. So a run's output is kept as the project's other lines are, its newest 5,000: enough to follow a run as it
  happens and read it soon after, not an archive. Its server sends every line before it reports the end, so a run
  read as ended has nothing more to come once a read after its end finds nothing. **Its outcome** is the job's: `succeeded` (exit code 0), or `failed` with the exit code
  (`the command exited with code 3`), the time limit, a command that could not start, or a server that went quiet.
- **Who may run one**: a token that reaches the deployment's environment (`Guard::Run`): production's for production
  or when none is named, a previews token for a preview's.
- **Metered as build minutes**: Weft's billing meters nothing (PRD, "Billing": "no usage metering"), so a run is
  held to what a build minute is held to (a build's limits and time limit) and spends a server's time as a build
  does, one job at a time.

## Why

- The app's server already has its build and its variables; running there needs no new copy of either, and keeps
  the command beside the database it is usually for.
- A copy keeps a run from changing what the app serves, as Heroku's one-off dynos run from the slug, not the dyno.
- Reusing the queue and its leases gives a run what a build has (a server alone, renewal while it runs, a report
  only its lease holder may make) for one more kind of job.

## Consequences

- A run waits behind a build on the same server, and a build behind a run: an agent does one job at a time.
- A run is not interactive: no console, no input. It is for commands that finish.
- A control plane from before runs cannot read the queue while a run waits in it: upgrade every control plane before
  anyone runs a command.
- A deployment whose server no longer has its build (an old one, cleared) fails its run, saying so.
- A command against an image app finds the image's programs, not the server's: a migration tool the image lacks is
  not there, as it would not be in `docker run`.
