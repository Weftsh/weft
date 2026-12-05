# 0081: Diagnose

Date: 2026-12-05. Status: accepted.

## Question

The PRD's "Support at scale" asks for "a Diagnose button that bundles agent health, recent events and config for
support." Weft already shows each of these somewhere (a server's row, the activity log, the storage page), but a
person asking for help had to gather them by hand, and a support bundle that is sent on must carry nothing secret.
What goes in the bundle, where does it come from, and how does a person get it?

## Decision

- **One read-only operation, `servers.diagnose`** (`GET /v1/servers/{id}/diagnose`, `weft servers diagnose <id>`,
  the MCP tool `diagnose_server`), for the team's members, as every server operation is. A server of another team, or
  one Weft does not know, is not found. It changes nothing and is not written to the audit trail.
- **What the control plane already knows, nothing fetched from the server**:
  - the server as `servers.list` shows it (status, where it is reached, memory, what it takes, the apps on it, the
    moves onto or off it, the domains it forwards);
  - how its agent is: the version it runs and the release the control plane names, when it last called and how long
    ago, whether it can take a release itself, when its team was told it went offline, and what the rollout of the
    release says of it once it took it or went back (decision 0069). A server whose agent never called has none;
  - the apps placed on it, with the memory each sets aside and when it was placed;
  - where the team's builds are kept: its bucket by endpoint, region, name and prefix, or each server's own disk;
  - the newest 50 entries of the team's activity log that name the server as a whole id, in what was done or why
    (`Activity::names`): `srv_1` is not named by an entry about `srv_10`. Activity has no server column; every entry
    about a server (the audit trail's paths, the offline watcher, moves, the autoscaler) names it in its words;
  - when it was made, and the control plane's version.
- **Nothing secret, held by tests that try**: no token of any kind, not the server's own key, not the command that
  adds Weft's SSH key (`add_key`, which `servers.list` shows for a server not yet installed, is dropped), not the
  bucket's key id or secret, and no variable's value or password, which nothing it reads holds.
- **`weft servers diagnose` says it in words** and ends with the command that saves the same bundle as JSON
  (`--json`), which the person sends to support; nothing is sent anywhere by Weft.
- **Diagnose on each server's row of the Servers page** saves the same bundle as a file named for the server and the
  day (`weft-srv_1-2026-12-05.json`) and says it is for support and holds nothing secret. The button's code loads
  after the page's first draw, so the page's budget is unchanged.

## Consequences

- Support sees the same facts the team sees, in one file, and never a secret: a bundle can be pasted into a ticket.
- What the agent itself saw (its own log, the server's disk and processes) is not in it: the control plane never
  reaches into a server for it. When support needs that, the agent's journal on the server is where it is
  (`journalctl -u weft-agent`).
- Picking a server's entries out of the activity by its id reads the newest 1,000 entries of the team's log: an entry
  older than that is not in the bundle.
