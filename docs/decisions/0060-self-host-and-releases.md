# 0060: Self-host in one command, and the release it installs

Date: 2026-12-04. Status: accepted; where a release may be cut from, and its Linux builds, changed by decision 0215.

## Question

The PRD: "Self-host: one command installs control plane and agent on one server", "Self-host on a fresh server
reaches first deploy in under 10 minutes", the CLI "distributed as a single binary", "Signed, reproducible release
binaries with SBOM" at release, and from Coolify's failures, "Self-host install must detect and adapt" to ports
another program already holds. Decision 0016 installs an agent and router on a server the control plane connects
to, from a release that holds only those two. What does a release hold, how does the CLI get installed, and what
does the one command do?

## Decision

- **A release is made by hand, as before** (`.github/workflows/release.yml`, `workflow_dispatch` on `main` with
  the version and the commit, decision 0215),
  and tagged `v<version>`. It holds, for x86-64 and arm64 Linux (static musl builds):
  - `weft-<version>-<target>.tar.gz`: `weft-agent` and `weft-router`, what every server downloads (decision 0016,
    unchanged);
  - `weft-control-plane-<version>-<target>.tar.gz`: `weft-control-plane`, the `weft` CLI and the dashboard's static
    build in `dashboard/`, what a self-hosted control plane runs;
  - `weft-cli-<version>-<target>.tar.gz`, for those two Linux targets and for Apple Silicon macOS
    (`aarch64-apple-darwin` only; no Intel Mac build, decision 0216): `weft` alone;
  - `install.sh` and `self-host.sh` (below), `SHA256SUMS` over every file (but the Mac's build, which is added later
    with a `SHA256SUMS.macos` of its own, decision 0216), and an SBOM of every dependency, Rust and JavaScript
    (`weft-<version>.spdx.json`).
- **The version is set when the binaries are built** (`WEFT_VERSION`, read at compile time into
  `weft_contracts::VERSION`): `weft --version`, the agent's hello, and the release a control plane tells its servers
  to download unless `WEFT_RELEASE_VERSION` says otherwise. A build without it says the workspace's own version.
  The workspace's version stays where it is, so `Cargo.lock` and `--locked` hold. The commit is set beside it
  (`WEFT_COMMIT`) and is only said, by `weft_contracts::release()` (`0.0.0+84464c4f0a1b`), which the control plane
  writes as it starts: it is never in `VERSION`, which names what servers download.
- **Rehearsed before the first release** (amended 10 December 2026). The workflow had never run: its macOS builds,
  packing, SBOM, signing and npm publish would first have run on a real release. With `rehearse` ticked it does all
  of that and publishes nothing (no tag, release, attestation or npm publish, which it runs with `--dry-run`),
  installs the CLI from what it packed with `install.sh` as a person would, and keeps every file as the run's
  artifact for a week. It needs no secret: it signs with Weft's key, checked as a release checks it, when the key is
  set, and otherwise with a key made for the run, which no agent trusts; its notes are `## Unreleased`.
- **Signed and accounted for.** Every file of a release gets a build provenance attestation, signed through
  GitHub's Sigstore integration with the workflow's own identity, so `gh attestation verify <file> --repo
  Weftsh/weft` says which workflow run made it, and which commit of `main` that run was of (the released one is in the
  run's name and the tag, decision 0215); the SBOM is attested the same way. The installers check
  each download against `SHA256SUMS` and refuse a mismatch. Builds are `--locked` from the pinned toolchain with
  paths remapped and `SOURCE_DATE_EPOCH` set to the commit's time; that a second build matches byte for byte is not
  checked yet.
- **The CLI: `curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/install.sh | sh`.** It picks the
  build for the system and processor, checks it, and puts `weft` in `/usr/local/bin` when it may write there, or
  `~/.local/bin`, saying which and whether that is on the `PATH`. `WEFT_VERSION` pins a release and
  `WEFT_INSTALL_DIR` a folder. `WEFT_RELEASES_URL` points both installers at a mirror (or a folder, as a `file://`
  URL), for a network that cannot reach GitHub.
- **Self-host: `curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/self-host.sh | sudo bash`.**
  On one Ubuntu or Debian server with systemd, as root, it:
  1. checks the processor, the system, systemd and root, and says what to fix;
  2. installs the control plane's release (checked), and Postgres from the system's packages unless
     `WEFT_DATABASE_URL` names one;
  3. makes the operator token and the key that seals secrets (and Postgres's password, when it installed Postgres),
     in `/etc/weft/control-plane.env`, readable by root alone, which systemd reads before it starts the control
     plane (the token is also kept in `/etc/weft/token`, root alone, for `weft` on the server);
  4. runs the control plane as its own system user under systemd, and waits for it to answer;
  5. connects this server to it through its own API (`weft servers connect`) and runs the install script the
     control plane makes for it (`weft servers install-script`), so this server is installed exactly as any other;
  6. waits for the server to come online and says where the dashboard is, how to point `weft` at it, and what to
     set for GitHub sign-in (a GitHub OAuth app's id and secret), which previews need.
  Running it again keeps the token, the key, the data, the ports and any line of the operator's own in the
  settings file, and installs the release asked for. Settings go after `sudo` (`... | sudo WEFT_DOMAIN=example.com
  bash`), as sudo passes nothing else on. The operator lets themselves in to the dashboard with
  `weft members add <their GitHub login>`, as on any control plane without open sign-up (decision 0041).
- **Ports are detected, not assumed.** The router takes 80 and 443 when they are free. When another program holds
  one (an existing nginx, say), the install script (this one's and decision 0016's alike) gives the router the next
  free port from 8080 and 8443, keeps that choice in `/etc/weft/router.env` for every later install, and says which
  program holds the port and what to forward to the router (including `/.well-known/acme-challenge/`, which HTTPS
  certificates need). The control plane takes 4700, or the next free port. Every install checks what it downloads
  against the release's `SHA256SUMS`, the servers' own included, and refuses what does not match; a mirror of
  your own builds (`WEFT_RELEASES_URL`) carries a `SHA256SUMS` beside them. (Decision 0189 later had a server's
  install check Weft's signature on `SHA256SUMS` as well, and since 21 December 2026 both of these scripts too.) A
  reinstall restarts the agent and the router, so a new release takes over at once (the agent's apps keep serving through it, decision 0034).
- **Names with no DNS to set up.** Without `WEFT_DOMAIN`, apps are named under `<address>.sslip.io` (a public
  wildcard DNS service that answers any name under it with the address in it, as Coolify defaults to), so
  `shop.203-0-113-9.sslip.io` reaches this server the moment it is installed. With `WEFT_DOMAIN=example.com`, apps
  are `<project>.example.com` and previews `<branch>--<project>.preview.example.com`, and the script says which
  wildcard records to add.
- **The control plane is reached on its own port, over HTTP, until it is put behind HTTPS.** It listens on every
  address so the CLI and browsers elsewhere reach it, and the script says so plainly: tokens and sessions cross
  the network in the clear until `WEFT_PUBLIC_URL` names an HTTPS address in front of it.
  `WEFT_LISTEN=127.0.0.1:4700` keeps it to the server (reached over `ssh -L`). The router fronting the control
  plane with a certificate of its own is left for later.

## What this leaves for later

- The control plane behind the router's own HTTPS, so a self-hosted dashboard has a certificate from the start.
- A second build in CI that checks a release byte for byte.
- `weft.sh/install` and `weft.sh/self-host` as short addresses for the two scripts.
- Upgrades from every supported version and one-command rollback (the PRD's gate for releases), which need a
  second release to upgrade from.
