# Not run here, and why

The cloud sandbox these runs are made in cannot reach these, so they are covered by contract suites against
stand-ins and wait for a run on a real machine:

- Signing in with GitHub itself, and preview sign-in through it: needs a GitHub OAuth app. Weft's side of both runs
  against the stand-in (flow 38, and the dashboard's features).
- Weft's GitHub App on GitHub itself: needs a registered App. Weft's side of the calls runs against a stand-in
  (flows 23 and 79).
- Pull request comments on GitHub itself: needs a token, or a registered App with "Pull requests: Read and write",
  and a repository to comment on (flows 72 and 79 ran against the stand-in).
- Servers made in a real cloud booting and calling in, and the autoscaler acting on them: needs a DigitalOcean,
  Hetzner or Vultr account. Weft's side of the calls runs against a stand-in (flow 19).
- Importing from Vercel's own API: needs a Vercel token. Weft's side of the calls runs against a stand-in (flow 20).
- Certificates over ACME from a real authority: needs one the sandbox may reach. Pebble, Let's Encrypt's test
  authority, issues them on GitHub's runner (`.github/workflows/pebble.yml`, decision 0101; green since 7 December).
- The install over SSH to the end, and self-hosting, with systemd itself and Postgres from the system's packages:
  need a server with systemd (flows 41 and 42 run both scripts to the end under a stand-in, with the stack's Postgres).
  The VM matrix runs the first on fresh Ubuntu 24.04, 26.04 and Debian 13 machines, x86-64 and arm64 (decision 0124),
  and the timed suites the second on GitHub's runners (decision 0123).
- An installed agent, not root, holding its apps to their limits in the cgroup systemd hands it: needs cgroup v2 and
  systemd 254 or later. The runc adapter's `delegation::on_systemd::` tests run it on CI (flow 65 runs the rest here).
- The Release workflow itself, its arm64 and macOS builds, the SBOM and the attestations: need GitHub's runners and a
  release to make (flow 40 makes the x86-64 Linux one here). Its rehearsal (decision 0060) runs all but the
  attestations and the publishing on GitHub's runners.
- A frozen app snapshotted as `nobody`, as it is on a server: this sandbox's root lacks `CAP_SYS_RESOURCE`, which
  CRIU needs (flow 31 used a scratch build with apps as root). The adapter's snapshot tests run it on CI.
