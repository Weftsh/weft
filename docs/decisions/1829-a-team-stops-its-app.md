# 1829: A team stops its app, and starts it again

Date: 2026-12-28. Status: accepted. Beside 0017, 0089 and 0185.

## Question

A team that moves a worker here from another host must know that a job never runs in both places, and one whose app does harm
must end it at once. What is a stop, and when is it said to be done?

## Decision

1. **The whole project stops**, previews, workers, crons and background jobs too: a cutover must have nothing left running.
2. **Domains, names and certificates stay**, and visitors get a page with status 503: the team means to come back.
3. **A push never starts it**, and builds nothing. `projects.start` does, and so does a production deploy that a person or an
   agent asks for since, as it goes live. Only that build runs until then: a fix goes out without the broken version first.
4. **Every other build is refused**, a promoted preview's too (0248): its result could not run. A promote or rollback to a
   build of production's works, and starts nothing. **So is one asked for before the stop**, also after a start: it
   never goes live and says to deploy again, so a start brings back what ran. If it waits, no server gets it; a server that
   has it ends it, at the latest after its check. A rebuild of a ready deployment (0036) is no such build: no number is
   compared, and it changes nothing that production points at. Of two asked for since the stop, the older is refused.
5. **It keeps its place and memory on its server**, so a start never fails for want of room. The price stays the same.
6. **Background jobs wait and use up no attempt**: they are still owed. A cron's missed times are not made up for.
7. **A command cron that runs ends by itself**, and the project says "stopping" until then: killed, it leaves work half done.
8. **`weft run` works**: a person asks for each, such as a migration during a cutover. "Stopped" says nothing of it.
9. **"Stopped" is said only when it is known.** A silent server may still run the app: "stopping" names it.
10. **A person or the operator stops and starts, never an agent token**, as for deleting. Opening that later is easy, taking it
    back is not.

**How it is kept**: a stop is a numbered fact on the project that routing tables are worked out from. **Every server of the
team is asked**, and answers for that number once nothing of the app runs or is built there, or is about to. It looks at its
table as it begins a build and before it starts the result. What goes live the control plane alone decides: a deploy keeps
the stop's number as it was asked for, compared as its build is handed out and in the write that moves production.
`specs/tla/ProjectStop.md` has the rules, each with a broken version that fails.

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
- **Letting the server's looks decide what goes live**: the stop may come after both, or be unread yet.
- **Asking only where the app is placed, or was by a server's last word or a list**: a server it has left names only what its
  table routes, while a cron runs on (`must-fail-named`), and a spread or failover (0177) leaves no row for a list.
- **"Stopped" after a set time**: a server out of reach still runs its apps.
