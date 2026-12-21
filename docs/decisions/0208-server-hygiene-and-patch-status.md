# 0208: Server Hygiene & Patch Status

Date: 2026-12-21. Status: accepted.

## Question

How does Weft surface patch and host-posture facts for a team's own servers without implying Weft is a managed
security product (EDR, intrusion detection, or 0-day protection)?

## Decision

- **Frame the feature as "Server Hygiene & Patch Status" only.** Copy in the API docs, CLI, MCP, dashboard, and
  this decision says the team owns the server's security. Weft never promises 0-day protection, EDR, intrusion
  detection, or managed security guarantees.
- **Read-only agent collection.** `weft-agent` periodically gathers structured posture checks on the host
  (pending Ubuntu security updates via update-notifier / apt-check only — never `apt-get -s`,
  `unattended-upgrades` health, `/var/run/reboot-required`, SSH password authentication, firewall active, TLS
  certificate expiry from the router's cert files, and agent / runtime version vs the control plane's target
  release). Checks never block deploys, never write package state, and degrade to "unknown" when a command or
  file is missing. Collection runs from house-keeping when no job is in progress, not from sync / claim /
  post-build route refresh, so slow probes cannot delay a deploy going live.
- **Separate agent route and store.** `POST /v1/agent/hygiene` carries a `HygieneReport`; Postgres keeps one row
  per server (`server_hygiene`). Freshness is two hours. Heartbeat / claim paths stay unchanged.
- **Surface on `servers.list`.** Each `ServerView` may include `hygiene` when a fresh report exists. Diagnose,
  CLI, MCP, and the dashboard Server Hygiene & Patch Status card reuse that shape. Optional `cve_summary` is an
  informational extension point (e.g. OSV / Trivy) and never gates a deploy.

## Why

- Teams bring their own Linux boxes. Hygiene facts help them see patch and posture debt on servers they already
  own; they do not transfer security ownership to Weft.
- A dedicated report (as disk writes and app states) keeps large structured payloads off the claim body and lets
  the agent rate-limit slow probes without delaying heartbeats.
- Explicit framing prevents product copy from drifting into managed-security claims.

## How it is proved

- Domain parsers for apt-check / updates-available, `sshd -T`, ufw/nftables status, and reboot-required, with
  deterministic unit tests.
- `HygieneStore` contract over fakes and Postgres; HTTP tests for team isolation and stale omission.
- Dashboard scenario and screenshots (1280px / 375px) for the Server Hygiene & Patch Status card.
- `CHANGELOG.md` under Unreleased names the feature in the user's words.
