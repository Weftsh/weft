# 0085: A project's whole log is kept on its servers and read from their routers through a short-lived link

Date: 2026-12-05. Status: accepted.

## Question

The PRD keeps heavy data on the customer's side: "The control plane receives health, summaries and events only.
When someone opens full logs or metrics, the browser fetches them from the customer's own router over a short-lived
signed URL; nothing heavy passes through or is stored in our cloud." Decisions 0008 and 0053 keep capped lines in the
control plane: the newest 5,000 lines of a project's stream, and the newest 2,000 of each build. Older lines were
reachable by nobody. How does someone (or an agent) read all of a project's log, without it passing through the
control plane?

## Decision

- **Kept on the server that printed it.** The agent already reads each line a project's processes, builds and router
  write, redacts it (decision 0008) and sends it. Once the control plane has taken a batch, the agent also appends its
  lines to the project's whole log on that server: `<data>/logs/<project>/<ms of its first line>.jsonl`, one JSON line
  each (`AgentLogLine`). A new file starts once the newest passes 16 MB. A project keeps 14 days on each server, and
  256 MB at most; the oldest files go first.
- **Read from the server's router with a grant.** `logs.whole` (`weft logs <project> --whole`, the MCP tool
  `get_whole_log`, and "Whole log" on the dashboard's Logs tab) answers one link for each of the team's servers that
  routes an app: `https://<host>/.weft/logs?grant=…`, on a host that server routes, good for five minutes. The grant
  is `{kind: "log-grant", project, host, issued_at, expires_at}`, signed by the control plane with the key its routers
  already check preview grants and share links with (decision 0020). A grant cannot be read as either of those, nor
  either of them as a grant.
- **The router answers it as plain text**: `<time> <process> <text>` per line, oldest first, streamed from the files.
  It answers only a good grant, for the host it was asked on, for a host it routes, before the host's app, its
  sign-in or a wake. Anything else is 404, the same answer as a project with no log on that server, so nothing about
  the server shows. The answer is never stored (`no-store`), never sniffed as anything but text, sandboxed if a
  browser renders it, and sends no referrer: the grant is in its address.
- **Eight may read one project's at a time on a server, and one who takes nothing for ten minutes is let go** (added
  21 December 2026). Each reader held a thread of the router's until it had taken the whole log; a piece is read on one
  now and waits for its reader without it. The ninth is asked to come back in a minute (503, `Retry-After`), and a
  reader let go before the end finds the answer cut off, never one that looks whole.
- **The CLI reads every link** and prints the lines of all the servers merged by time, so `weft logs shop --whole |
  grep` works as on one machine; `--json` prints the links. It takes every server's part from the start, as fast as it
  comes (added 22 December 2026), and what is not printed yet waits in a file with no name in the machine's temporary
  folder (`TMPDIR`), gone with the command: after an app moved, all of one server's lines come after the other's, and
  printing those, or reading them in a pager, may take longer than a router waits. A link opened only when its turn came
  would have run out, and nothing says when that is before its first line is read. Where the disk has no room, a
  server's part is taken as it is printed. The dashboard opens each in a new tab. Where a server's
  names do not resolve to it yet (a test stack, a server being set up), `WEFT_LINKS_VIA=<http://address:port>` has
  the CLI read each link through that address with the link's host as its `Host`, as `WEFT_UPTIME_VIA` does for the
  control plane's checks.

## Why

The whole log stays on the customer's servers, as the PRD has it: the control plane signs a link and never holds or
relays a line beyond the stream it already keeps. The grant is the share link's mechanism: a key the routers already
have, and a host the link was made for. It lasts five minutes because it is a credential in an address. Appending what
the control plane took keeps one rule for both places: the same lines, redacted once, in the same order.

## Consequences

- A line reaches the whole log once the control plane takes it. While it cannot be reached, or an app prints faster than
  it is sent, lines wait in the process's own output, as much of them as this log keeps of a project, by the same
  constant (`weft_os::output::WAITING`): none is lost that this log would have kept (decisions 0008 and 0217).
- A server with no app routed on it has no host to be reached by, so it has no link: what it kept stays on it until an
  app is routed there again, for 14 days at most.
- The stream's 5,000 lines and each build's 2,000 stay in the control plane, for `weft logs --follow`, the dashboard
  and the MCP tools that read lines.
- Metrics stay as decision 0054 has them: per-minute counts the router keeps and the control plane is sent. They are
  summaries already.
