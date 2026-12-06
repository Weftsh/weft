# 0016: Connecting a server over SSH, once

Date: 2026-12-02. Status: accepted; the supported systems are provisional (an open question in the PRD).

## Question

The PRD's first core flow: "Paste host, user and port; add our generated public key → we SSH in once, check
the OS, install the agent and router → the agent dials out to the control plane and SSH goes idle." weft.sh
answers the security objection the same way ("We use SSH once to install. After that an agent on your server
connects out to us"). How is a server connected, and what is checked before anything is installed?

## Decision

- **`weft servers connect <host> [--user] [--port]`** records the server and makes it a key of its own: an
  Ed25519 key pair whose private half is sealed at rest under `WEFT_SECRET_KEY` and never shown. The answer is
  the public key and the one line that adds it to the server's `authorized_keys`.
- **`weft servers install <id>`** connects over SSH with that key (the `RemoteShell` port; russh in
  `weft-adapter-ssh`), asks the server what it is with one read-only command (`FACTS_COMMAND`: `uname -m`,
  `/etc/os-release`, systemd, root or `sudo -n`, memory), runs the check below, and only on a server that
  passes runs the install script, as root or through `sudo -n`. The agent it starts dials out, and the server
  shows as online; until then it is listed as `not installed`. `weft servers connect` prints this command.
- **The server's own key is trusted on first use and held to after.** The key it presents on the first
  connection that runs is kept with the server (`ServerStore::pin_host_key`); any later connection to a
  server presenting another is refused before Weft signs in or sends anything, with both keys named. A
  reinstalled server is connected again, which makes it a new key and a new id.
- **`weft servers install-script <id>`** prints the same script, for an install by hand
  (`weft servers install-script srv_… | ssh root@host bash`).
- **The check comes first, and says exactly what to fix** (`weft_domain::check_server`): the processor
  (x86-64 or arm64), the system (provisionally Ubuntu 22.04 or later and Debian 12 or later, the PRD's "first";
  Ubuntu 24.04 and Debian 13 since decision 0091), systemd, and root or passwordless sudo. Less than 1 GiB of memory is a warning, not a refusal.
- **The install script is generated, not hand-written per server** (`weft_application::install_script`), and
  tested as text. Its body is one function called with standard input closed, so bash reads all of it before
  any of it runs, and nothing it runs (apt, dpkg) can read the rest of the script piped to it. It installs the
  agent and router binaries for the processor, a `weft` system user, the agent's settings in
  `/etc/weft/agent.env` (readable by root only), and two systemd services. The router listens on port 80
  without running as root. Secrets reach the server inside the script on SSH's standard input, never on a
  command line, where `ps` would show them.
- **Binaries come from a release** (`WEFT_RELEASES_URL`, GitHub releases by default; `WEFT_RELEASE_VERSION`,
  the control plane's own version by default): static musl builds for x86-64 and arm64, made by
  `.github/workflows/release.yml`, a workflow started by hand (`workflow_dispatch`), as the CI budget asks of
  anything heavy. Until a release is published, an install has nothing to download.

## What this leaves for later

- Rotating and revoking the key in one click, and keeping each SSH session in the audit trail.
- A token per server for its agent, instead of the one agent token every server shares today: done in
  decision 0041, a key per server signed by the control plane.
- Signed releases and staged agent updates (`specs/tla/AgentUpdate.tla`).
