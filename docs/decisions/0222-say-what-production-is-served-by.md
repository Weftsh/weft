# 0222: Say what production is served by until its server has the build

Date: 22 December 2026. Status: accepted. Builds on 0036 (rebuild where missing) and 0097 (what each app is doing).

`weft promote` and `weft rollback` answered "now serves" the moment production pointed at a deployment. A server that has
no build of it builds it first, for minutes, and visitors get the deployment before until then (decision 0036). Only a
line in the project's log said so, and nothing did where that build failed.

## Decision

- **The agent says it.** With what it says of its apps, an agent names on the app it serves the deployment that app stands
  in for, and why that deployment's last build there failed (`stands_in_for`). It says so of production alone. A failure is
  said once the report of the build was answered. Once nothing waits for the build it is forgotten, at once where the build
  is there and otherwise ten minutes after it failed: until about then it is not tried again, so production rolled back and
  promoted again meanwhile finds it as it was.
- **It is not said that a build runs.** A build waits for its turn on the server, and for the next try after a failure,
  which an agent started again has forgotten. So without a failure the list says that the server "has yet to build it",
  which holds in each case; the project's log has the build itself.
- **It goes on saying it while it builds.** What an agent says of its apps counts for three minutes, and it said nothing
  while a job ran. It is sent beside the job now, as the routing table is read beside it.
- **The deployment production points at shows it** (`moving_over`): the server, the deployment it serves meanwhile and why
  the last build failed, in `weft deployments list`, over MCP and in the dashboard. The activity log has a line for the
  first failure; the build is tried again within ten minutes, as any missing build is.
- **Every server that is behind is said**, not only the first. While production is spread across servers (decision 0178),
  its home and a spread can both lack the build, as after a rollback. The first stays in `moving_over`, which clients
  read already; the others are beside it, in `also_moving_over`. The dashboard names whose visitors get the deployment
  before, and says "visitors" where none of production's servers serves the new one.
- **An answer claims no more than the server said.** A promote or a rollback says "now serves" only where the server's own
  word, three minutes old at most, is that it serves that deployment. Else it names the server (`switching`), which moves
  over at once if it still has the build. The dashboard reads the list again three seconds later.

## Why

- The control plane does not know which builds a server still has: a server removes them to keep room on its disk, and
  production may have moved since. Asking it before answering would hold the answer until its next call, for a build that
  is nearly always there.
- An older agent says nothing new, and its deployments show what they did. An older control plane passes over the new field.

Migration 0114 only adds two columns that may be empty.
