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
- **A file nobody could read is not a file that is not there** (changed 21 December 2026). The agent runs as `weft`,
  not root, and cloud-init writes its own sshd drop-in for root alone: passed over in silence, a server with passwords
  on read `ok`. The agent reads the host only through `bins/agent/src/host_files.rs`, which says each file is said,
  absent or unreadable, and each check is judged in the domain as the program whose file it is judges it:
  - sshd (`hygiene_sshd`): the main file from the top, each `Include` where it stands and only if it is there, the
    first value of a setting the one that counts, and passwords on when nothing says otherwise. A `Match` block that
    turns them on counts as on, since it does for whomever it matches; so does keyboard-interactive with PAM, which
    asks for the same password. An unreadable file that comes before the value was decided leaves it unknown. Not
    seen: a `Match` block in a file nobody could read, after the value was decided.
  - apt (`hygiene_apt`): the files apt reads in `apt.conf.d` (not `.ucf-dist` or `.dpkg-old`), then `apt.conf`, the
    last value the one that counts. Upgrades are `active` only when `APT::Periodic::Unattended-Upgrade` asks for
    them, `APT::Periodic::Enable` does not stop them, `unattended-upgrade` is installed and `apt-daily-upgrade.timer`
    is enabled and not masked: any of these missing is `inactive`, apt's own default being never. A file apt refuses
    stops every run of apt, so it leaves the answer unknown: a statement ends at its `;`, `#clear` and `#include` too,
    and one without is a syntax error, not a directive that ends with its line.
  - update-notifier's counts: only while apt's lists are at most three days old, by the stamp apt leaves when an
    update of them all succeeds (`/var/lib/apt/periodic/update-success-stamp`). The counts' own file is written again
    after any package changes, from the same old lists, so its age says nothing. A mirror that serves old lists,
    signed and still in date, is not seen.
- **A server's words are cut where they are read** (changed 21 December 2026). Whoever has a server's key writes what
  they like in its report, and everyone who reads the server is shown it, in a terminal too. The words an agent says of
  itself are `OneLine<N>` in the domain: reading one keeps at most `N` characters and makes a space of anything that
  would break the line or move the cursor, so neither the wire nor a row kept before this can bring more. The agent's
  other calls are held the same way (its version, why it went back from a release, why its bucket does not answer).
- **Certificates are those visitors meet** (changed 21 December 2026). The router keeps a certificate's file when its
  name is gone, so a preview closed long ago read as a certificate that ran out. `tls_cert_expires_in_days` is now the
  fewest days left over the names this server's routing table serves, each by the later of its own certificate and the
  wildcard over it, as the router picks between them. A name still without one is not counted. The router removes a
  certificate and its key from disk once it has run out and its name is no longer served.
- **What a server said goes with it** (changed 21 December 2026). Removing a server deletes its report and its word on
  its apps in the same transaction, migration 0091 deletes what earlier removals left, and a server shown as removed
  shows neither. A report is taken only for a server of the caller's team, the operator's agent token included.
- **How full the disk is, while there is time to act** (changed 29 December 2026). The report has `disk`: the percent of
  the space and of the inodes used on the filesystem the agent's data folder is on, and the percent of space the agent
  keeps free there (`WEFT_DISK_FLOOR`, decision 0185). It is the one check not read from a file: `statvfs`, as the floor
  itself is read, and still no program. Used is what is not free to a user that is not root, rounded up, so that it and
  what a refused build says is free make 100.
  - A server needs attention from twice its floor, but at most ten points above it: by default from 80% of the space or
    90% of the inodes, both said when both are short. Twice alone would call a disk with a floor of 50 always full.
  - It is no part of what `ok` rests on. A report without `disk` (an older agent, a disk nobody could read, a filesystem
    that counts no inodes) stands as it did before, and never reads `unknown` for it.
  - A percent above 100 is cut to 100 as it is read, on the wire and out of the store, as a server's words are cut.
  - The report goes out every 30 minutes, so a disk filled faster than that meets the floor first.
- **Whether SSH guessing is blocked** (changed 29 December 2026). The report has `ssh_guard`: whether the guard is on and
  how many addresses it blocks, never which. It is read from the file the runtime service leaves for it,
  `/run/weft-runtime/ssh-guard.json`, and left out where that is missing, unreadable or older than five minutes.
  - It says one thing more of passwords that are on: `SSH passwords on, guessing not blocked by Weft`. Passwords on
    need attention with the guard on too, since guesses from many addresses still get through.
  - The texts say no more than Weft knows. They first said `guessing not blocked` and `3 addresses now`. But the guard is
    off by default on a connected server (decision 2042), whose owner may run fail2ban or sshguard, so `diagnose` says
    `Weft is not blocking SSH guessing.` And the count is as old as the report, which goes out every 30 minutes, while a
    block lasts ten, so it says `3 addresses when it last reported.`
  - With passwords off, or not known, it changes neither the standing nor the summary. Not reported, it is no check left
    unanswered.

## Why

- Teams bring their own Linux boxes. Hygiene facts help them see patch and posture debt on servers they already
  own; they do not transfer security ownership to Weft.
- A dedicated report (as disk writes and app states) keeps large structured payloads off the claim body and lets
  the agent rate-limit slow probes without delaying heartbeats.
- Explicit framing prevents product copy from drifting into managed-security claims.

## How it is proved

- Domain parsers for updates-available, sshd's config and what it includes, ufw/nftables, apt's config, and
  reboot-required, with deterministic unit tests — including `HygieneStanding::Unknown` when only agent version /
  `cve_summary.source = "none"` are present.
- A property over any report, `never_says_ok_while_a_check_is_unknown`; and the report is taken apart field by field
  where it is judged, so a check added to it does not compile until someone says how it counts.
- Agent `collect_from(root, …)` fixture test materialises Weft lockdown files (`00-weft.conf`,
  `52weft-upgrades`, `/etc/weft/firewall.nft`) beside conflicting provider defaults and asserts locked-down
  posture. Others spoil one file at a time of an Ubuntu server on which every check is well: a drop-in nobody can read,
  lists gone old, a masked timer, a package removed with its config left behind.
- The Rust rule pack refuses a read in the collector that goes around `host_files` (`hygiene-read-around`), a program
  started in either (`hygiene-starts-a-program`), and a call
  to the control plane made with the lock a job is worked on under held (`call-under-job-lock`): the report was once
  sent so, and a job claimed meanwhile lost its lease.
- `cargo xtask check` names every text field an agent can fill, through the types inside its calls, that nothing holds to
  a length (`xtask/src/security/agent_words.rs`).
- `HygieneStore` contract over fakes and Postgres; HTTP tests for team isolation and stale omission (>2h).
- A test over the migrations: every table with a column that names a server is cleared as the server is removed, or is
  listed with why its rows stay (`crates/adapters/postgres/src/pool_tests.rs`).
- Dashboard scenario and screenshots (1280px / 375px) for the Server Hygiene & Patch Status card.
- `CHANGELOG.md` under Unreleased names the feature in the user's words.
