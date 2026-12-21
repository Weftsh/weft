# 0212: Server Hygiene & Patch Status

Date: 2026-12-21. Status: accepted.

## Question

How does Weft surface patch and host-posture facts for a team's own servers without implying Weft is a managed
security product (EDR, intrusion detection, or 0-day protection)?

## Decision

- **Frame the feature as "Server Hygiene & Patch Status" only.** Copy in the API docs, CLI, MCP, dashboard, and
  this decision says the team owns the server's security. Weft never promises 0-day protection, EDR, intrusion
  detection, or managed security guarantees.
- **Read-only agent collection.** `weft-agent` periodically gathers structured posture checks from **host files
  only** (no subprocesses): Ubuntu's update-notifier `updates-available`, unattended-upgrades apt config,
  `/var/run/reboot-required`, `sshd_config`, `ufw.conf`, TLS certificate expiry from the router's cert files, and
  agent / runtime version from the release symlink vs the control plane's target. Checks never block deploys,
  never write package state, and degrade to "unknown" when a file is missing. Collection runs from house-keeping
  when no job is in progress, not from sync / claim / post-build route refresh — and never shells out to
  apt-check, apt-get, systemctl, sshd, or ufw, which stalled the features suite's 3 s waiting-agent deploy on CI.
- **Separate agent route and store.** `POST /v1/agent/hygiene` carries a `HygieneReport`; Postgres keeps one row
  per server (`server_hygiene`). Freshness is two hours. Heartbeat / claim paths stay unchanged.
- **Surface on `servers.list`.** Each `ServerView` may include `hygiene` when a fresh report exists. Diagnose,
  CLI, MCP, and the dashboard Server Hygiene & Patch Status card reuse that shape. Optional `cve_summary` is an
  informational extension point (e.g. OSV / Trivy) and never gates a deploy.

- **`ok` is earned, and what is not known is said** (changed 21 December 2026). A report read `ok` when nothing it had
  read was bad, so a Debian server (no update-notifier) or one with nothing readable but a certificate said "checks
  look clear" with its patch status never learned. A report is now `attention` when any check found something, `ok`
  only when all four checks it rests on (security updates waiting, unattended-upgrades, SSH passwords, firewall) were
  answered and answered well, and `unknown` otherwise. The view names each unanswered one in `unknown`, and `summary`
  says the whole report in one line, made once in the domain and shown as it is by `weft servers list`, `weft servers
  diagnose` and the dashboard. `reboot_required` stays a plain bool on the wire: false means no file asks for a
  restart. A server with none of Ubuntu's update-notifier therefore stays `unknown` however well it is kept, since
  nobody counted its updates.
- **What a file says, and no more** (changed 21 December 2026). Ubuntu's `updates-available` lists what this server
  would install, a line for each place security updates come from, and beside them what Ubuntu Pro would add for a
  subscription. The lines are added up and the offers left out: read before as the count itself, "1 additional
  security update can be applied with ESM Apps" hid the twelve waiting above it. `firewall_active` keeps its name on
  the wire and means that a firewall is configured (Weft's own table, or ufw enabled): the rules the kernel has loaded
  take root to read, which the agent is not, so the CLI and the dashboard say "no firewall configured", never that
  one is off. A comment that names Weft's table is not a table.

## Why

- Teams bring their own Linux boxes. Hygiene facts help them see patch and posture debt on servers they already
  own; they do not transfer security ownership to Weft.
- A dedicated report (as disk writes and app states) keeps large structured payloads off the claim body and lets
  the agent rate-limit slow probes without delaying heartbeats.
- Explicit framing prevents product copy from drifting into managed-security claims.

## How it is proved

- Domain parsers for updates-available, sshd_config (`PasswordAuthentication` / `Match`), ufw/nftables, apt
  `Unattended-Upgrade` (last assignment wins), and reboot-required, with deterministic unit tests — including
  `HygieneStanding::Unknown` when only agent version / `cve_summary.source = "none"` are present.
- A property over any report, `never_says_ok_while_a_check_is_unknown`; and the report is taken apart field by field
  where it is judged, so a check added to it does not compile until someone says how it counts.
- Agent `collect_from(root, …)` fixture test materialises Weft lockdown files (`00-weft.conf`,
  `52weft-upgrades`, `/etc/weft/firewall.nft`) beside conflicting provider defaults and asserts locked-down
  posture.
- `HygieneStore` contract over fakes and Postgres; HTTP tests for team isolation and stale omission (>2h).
- Dashboard scenario and screenshots (1280px / 375px) for the Server Hygiene & Patch Status card.
- `CHANGELOG.md` under Unreleased names the feature in the user's words.
