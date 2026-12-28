# 1829: A team stops its app, and starts it again

Date: 2026-12-28. Status: accepted. Beside 0017 (freeze), 0089 (takedown) and 0185 (disk floor).

## Question

A team that moves a worker here from another host must know that a job never runs in both places, and one whose app does harm
must end it at once. What is a stop, and when is it said to be done?

## Decision

1. **The whole project stops**, previews, workers, crons and background jobs too: a cutover must have nothing left running.
2. **Domains, names and certificates stay**, and visitors get a page with status 503: the team means to come back.
3. **A push never starts it**, and builds nothing. `projects.start` does, and so does a production deploy that a person or an
   agent asks for since, as it goes live. Only that build runs until then: a fix goes out without the broken version first.
4. **Every other build is refused**, a promoted preview's too (0248): its result could not run. A promote or rollback to a
   build of production's works, and starts nothing. **So is one from before the stop**: queued, it is not built; under way, it
   is not started. It never goes live, and says to deploy again. A start brings back what ran.
5. **It keeps its place and memory on its server**, so that a start never fails for want of room. The price stays the same.
6. **Background jobs wait and use up no attempt**: they are still owed. A cron's missed times are not made up for.
7. **A command cron that runs ends by itself**, and the project says "stopping" until then: killed, it leaves work half done.
8. **`weft run` works**: a person asks for each, such as a migration during a cutover. "Stopped" says nothing of it.
9. **"Stopped" is said only when it is known.** A silent server may still run the app: "stopping" names it.
10. **A person or the operator stops and starts, never an agent token**, as for deleting. Opening that later is easy, taking it
    back is not.

**How it is kept**: a stop is a numbered fact on the project that routing tables are worked out from. **Every server of the
team is asked**, and answers for that number once nothing of the app runs or is built there, or is about to. It looks at its
table as it begins a build and before it starts the result, so "stopped" stays true whatever is still queued. A deploy is
noted as the one that starts the app before its build is queued. The rules, each with a broken
version that fails, are in `specs/tla/ProjectStop.md`.

## What it is not

- **A takedown (0089)** is the operator's or the reputation check's, takes the names out of DNS, and only the operator ends it.
  A project with both is as taken down, and still stopped once put back.
- **A freeze (0017)** is for want of visitors, ends no worker or cron, and a visit ends it. No visit wakes a stopped app.
- **The disk floor's stop (0185)** is a server's, of one deployment, which reads as `failed`. A stop takes its route away, so
  the server forgets it, and a start runs it again: a person asked.

## Consequences

One server out of reach keeps a project at "stopping", also if it never ran it, until it answers or is removed from the team.
So does one whose agent is older than #1836.

## Not chosen

- **Waiting until no older build is queued**: one queued late or tried again would make "stopped" untrue.
- **Letting such a build go live unstarted**: a start would bring up a version that never stood its check.
- **Asking only where the app is placed, moving or spread, and servers whose last word names it**: one it has left names only
  what its table routes, while a cron it started runs on (`must-fail-named`).
- **A list of every server it ever ran on**: an ended spread and a failover (0177) leave no row, and one place that forgets to
  write the list makes "stopped" untrue.
- **"Stopped" after a set time**: a server out of reach runs its apps for as long as it likes.
