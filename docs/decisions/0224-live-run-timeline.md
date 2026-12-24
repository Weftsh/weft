# 0224: a live run timeline from real progress

Date: 2026-12-21. Status: accepted. Adds to decisions 0053 (build logs) and 0042 (the dashboard).

## Question

A deploy or a server being made showed only a coarse status (`building`, `provisioning`). People could not see
which real phase was under way, whether a health wait was retrying, or how long the run had taken, without
reading the raw log. Fake percentages would lie; the timeline has to be driven by what the agent and the
control plane already know.

## Decision

- **Four deploy steps**, each a real agent phase: `clone` (git fetch or folder archive), `build` (commands),
  `health` (wait until the web process listens), `cutover` (publish upstreams / ready). Labels: Clone, Build,
  Health check, Cutover & TLS.
- **Four provision steps**, each a real server phase: `create` (droplet / machine), `install` (agent not yet
  online), `edge` (edge address when pending), `ready`. Labels: Create droplet, Install runtime, Connect edge,
  Ready.
- **Progress markers** in the build log: lines `weft:progress step=…` with optional `sub=…`, `retry=N
  reason=…`, and `done`. The domain parses them; the agent emits them beside the work they name. No marker,
  no advance: the UI never invents a percent.
- **Retries self-heal**: an active retry branch collapses when the step later completes; the step keeps
  `retry_count` for a ↻ N pill.
- **Coarse without events**: a deploy's timeline is built from revision status and `waits`; a server's from
  standing, address and edge pending. Fine events enrich the same shape later.
- **Wire**: `DeploymentView` and `ServerView` carry optional `timeline` (`TimelineView`), skipped when absent
  so existing clients stay valid.

Changed 21 December 2026: a build's own commands print into the same log, so whoever chooses what a build prints
chooses these lines too. A marker longer than 512 characters is not read (the agent writes about a hundred), and
what is read is read in time that grows with the line: a run of spaces is passed over once, where it was read again
from each of its spaces, and a build printing a thousand lines of them froze the page that shows it for minutes.

Changed 24 December 2026: the dashboard's Logs tab and a deployment's Build output leave out every line that starts with
`weft:progress`, whether the timeline can read it or not. Nobody outside Weft can read them, and Run details tells the
same steps in words. Only those two views do: `logs.get`, `deployments.logs`, `weft logs`, MCP and the whole log keep
the lines, since a program or an agent that follows a deploy may read its steps from them.

Changed 23 December 2026: the last deploy step is called Cutover, no longer "Cutover & TLS", and its id stays
`cutover`. A step says only what the deploy itself has seen: visitors were switched to the new version. The
certificate is the router's work and may come later, so the step said complete while a new project's visitors were
still refused.

Changed 24 December 2026: the first provision step is called Create server, no longer "Create droplet", and its id stays
`create`. A droplet is DigitalOcean's word, and Weft makes servers in Hetzner and Vultr too. A server a person connected
has three steps, Install runtime, Connect edge and Ready: Weft did not create it, so nothing says it did.

A connected server that is `not installed` waits for a person to add Weft's key, so its row draws no timeline: a
spinner and a clock said Weft was at work when nothing happened until somebody acted. The page that pressed an install
button draws it, counting from the press, until the server is online or the install is refused. The browser tab keeps it,
not the row: somebody who opens another page of the dashboard and comes back still finds it, or why it was refused. One
install at a time runs for a server from that tab, so while one does, neither button can be pressed. The control plane
keeps no record that an install runs, and none was added for this: another tab, the page loaded again, or an install by
`weft servers install` or by hand, shows the server as `not installed` until its agent calls. The API's `timeline` is there either way, in the same
shape. A server's timeline is headed by the step it is at, since the row says its id and provider right above it.

## Held by

Domain tests of step mapping, retry collapse, failed terminal, elapsed words and `parse_progress_line`; a test on
each side, the domain's and the dashboard's, that counts how many characters reading a line takes; the fuzz target
`request_values`, which reads any text as a progress line and what it read again from how it is written;
contract OpenAPI and TypeScript held to the new optional field; agent build and health paths emit the markers.
