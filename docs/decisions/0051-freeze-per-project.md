# 0051: Each project says when its apps freeze

Date: 2026-12-03. Status: accepted.

## Question

The PRD: "Per app: always-on, or freeze after N idle minutes. Default: previews freeze, production stays on."
Decision 0017 built the freeze and wake handshake with one setting for the whole platform
(`WEFT_FREEZE_PREVIEWS_AFTER`): previews after 15 idle minutes, production never. A project whose previews a
team opens all day, or whose production is a side project that should freeze too, could not say so. Where does
the choice live, what can it say, and how does it reach the router?

## Decision

- **On the project, for previews and for production apart** (`weft_domain::FreezePolicy`). Each is `default`,
  `never`, or a whole number of idle minutes from 1 to 10,080 (a week; longer is never in all but name).
  `default` is the platform's: previews after `WEFT_FREEZE_PREVIEWS_AFTER`, production never. It is an "app" in
  the PRD's sense because a project's previews and its production are the apps people think of; one setting per
  branch would be a setting nobody finds.
- **Set with `projects.update`** (`--freeze-previews`, `--freeze-production`, the MCP tool's
  `freeze_previews` and `freeze_production`), shown by `projects.get` as each setting and what it comes to in
  minutes, with what `default` comes to for previews here (so a screen can name it whatever the project chose).
  A value that cannot be read is refused before anything changes, the root directory included. The dashboard's
  Settings tab has a "Freezes" line in words and the same choices: previews Weft's default, always on or a number
  of minutes; production always on or a number of minutes (its default is always on, so `never` and `default`
  read the same there, and the tab leaves whichever it holds as it is).
  Postgres keeps it as two nullable columns: nothing for the default, 0 for never, else minutes.
- **It reaches the router in the routing table it already gets**: each host's `freeze_after_seconds`, which a
  change announces at once (any write does, decision 0043), so it applies without a deploy.
- **One process, one policy.** The router freezes an app only when every host it answers on lets it, after the
  longest limit (decision 0017). So every host of production's build carries production's limit: its own name,
  its custom domains, and its branch's preview name, where the same process answers. Otherwise a preview
  default would hold production on past its own limit, and `--freeze-previews never` would keep production on.
- **An app with a cron stays as busy as its cron**: a cron is a request like any other, so production with a
  cron every minute never idles a minute, and a cron's request wakes a frozen app. That is Vercel's meaning of
  a cron, and the hand run found it (e2e flow 30).

## What this leaves for later

- Freezing as a checkpoint to the team's bucket or disk (CRIU through runc) instead of spinning down: the PRD's
  snapshot, waiting on CRIU in an environment that can install it. Done on the server's disk in decision 0052.
- A free plan's own limits on always-on apps, with the metering the PRD asks for from day one.
