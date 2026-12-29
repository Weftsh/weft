# 2051: How a service runs on a team's server, and how it goes

Date: 2026-12-29. Status: accepted. Adds to 0214. Beside 0132, 0167 and 0185.

## Question

0214 says what a service is, and not what runs it. Who does, how does an app reach it, and what becomes of its data when it
is deleted, its server is drained or lost, a newer image is out, or the disk is full? A mistake here removes a database.

## Decision

1. **The root runtime service runs it (0132), as an ordinary user**: the agent's, inside too, with no capabilities. Postgres
   refuses to run as root, which is how an image runs in an app's container (0077). A server that cannot do that (plain
   processes, gVisor, an older release) takes no service and says why.
2. **An app reaches it on a port for that app and that service, which the router listens on.** The port says who asks, and
   nothing an app sends can change it (0167). On one port for all, only the password would keep an app from another's data.
3. **A service stays on its server**, where its data is: copying it while it is written to is a feature of its own. A drain
   leaves it there and says so. A server with a service on it is not removed. One that is lost takes the data with it: the
   backups remain. 0214's name would let it move; nothing does.
4. **A delete removes its container and its data at once, and leaves its backups.** The person asked for it, and data
   kept to be safe fills a disk unseen.
   - The name is free at once. A new service has a new id, so no word on the old one means it.
   - The control plane remembers what a server has to remove until that server says it is gone, however long it is away.
     Retiring the server ends that.
   - **A server removes data only for an id that is named as deleted.** What is not named is stopped, keeps its data
     and runs again once named. Told nothing, a server changes nothing. So an answer that is short, old or lost at
     most stops a database.
   - What it was told holds passwords, so it is kept in memory alone. Restarted while the control plane is away, it
     runs its apps, from `routes.json`, without their database until that answers.
5. **It keeps the image it was started with**, by digest. One major version of Postgres does not open another's data, and a
   release of Weft would restart every database. A newer image comes with a new service, restored from a backup.
6. **The disk floor (0185) counts what it writes and stops it last**, after an app that grew. Its data and image are never
   removed to make room. It starts again by itself once the disk is above twice the floor, as no deploy would start it. It has
   no disk limit of its own, as no app has: the floor replaces the one 0214 asked for.

## How it is kept

`specs/tla/ServiceRuns.tla` holds 3 and 4 (`ServiceRuns.md` has its claims). It asks of the code:

- **The control plane** remembers every deleted service that had a server, which may have asked a moment before (since
  #2056; until then, only one an answer had named). It places a service in the step that finds the server active, and
  retires a server in the step that finds no service on it.
- **The runtime's start**, which may come after its agent is gone, leaves a container that is there, and does nothing where
  there is no data folder. A look at what runs waits for a start under way, also an earlier agent's.
- **The agent** looks at what runs once more after the folder is gone, before it says "removed", and asks again until it was
  told what is kept now. Its steps on one service run in turn, each judged on what it was told last.

The changes that build 1, 2, 5 and 6 hold those, 6 with `DiskFloor.tla`.

## Not chosen

- **Removing what is no longer named**, as for an app: one short answer would remove every database there.
- **Forgetting a service at its delete**: a server that was away would keep it for good.
- **Keeping data for some days after a delete**: it needs a screen, an end and a way back. A backup has all three.
