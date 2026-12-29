# 2071: Which commands reach a team's services

Date: 2026-12-29. Status: accepted. Adds to 2051. Beside 0062, 0083 and 0095.

## Question

An app reaches the services its project is linked to (2051). A server runs more for a project than its app: installs, builds,
migrations, one-off commands, crons. Which of those reach its database, and what happens when one cannot?

## Decision

1. **A release command, `weft run` and a command cron do**, as their app does: what is linked in its environment, by the same
   names, on the revision's own ports. They are the project's own words, run on purpose against what is deployed, and a
   migration is what they are mostly for.
2. **A build does not**: not its install, not its build command, not a step of a Dockerfile, nor an `ignoreCommand` or the
   browser that takes a preview's picture. They run whatever a branch and its packages hold.
3. **A command that cannot be given its way to each service fails before it starts and says why.** An app starts without and
   says so, since it serves what it can. A migration without its database, or against another, is a mistake. So these fail too:
   - one whose project is linked to two services on one port, of which an app gets the first;
   - one of a deployment no address leads to any more, as nothing says whether it is production's;
   - one on a server whose apps run in containers and whose commands could not.
4. **A command counts as its revision's** while it runs, so the revision's ports stay (`specs/tla/CallerPorts.tla`).

Where apps run as plain processes nothing changes: no app reaches a service there (2051).
