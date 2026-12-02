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
- **`weft servers install-script <id>`** prints that server's install script, to pipe into a root shell on it
  (`weft servers install-script srv_… | ssh root@host bash`); `weft servers connect` prints that line. The
  agent it starts dials out, and the server shows as online; until then it is listed as `not installed`.
- **`weft servers install <id>`** (next) does the same over SSH itself, with the server's key: it runs the
  check below first, then the script.
- **The check comes first, and says exactly what to fix** (`weft_domain::check_server`): the processor
  (x86-64 or arm64), the system (provisionally Ubuntu 22.04 or later and Debian 12 or later, the PRD's "first"),
  systemd, and root or passwordless sudo. Less than 1 GiB of memory is a warning, not a refusal.
- **The install script is generated, not hand-written per server** (`weft_application::install_script`), and
  tested as text: it installs the agent and router binaries for the processor, a `weft` system user, the
  agent's settings in `/etc/weft/agent.env` (readable by root only), and two systemd services. The router
  listens on port 80 without running as root. Secrets reach the server inside the script on SSH's standard
  input, never on a command line, where `ps` would show them.
- **Binaries come from a release** (`WEFT_RELEASES_URL`, GitHub releases by default; `WEFT_RELEASE_VERSION`,
  the control plane's own version by default): static musl builds for x86-64 and arm64, made by
  `.github/workflows/release.yml`, a workflow started by hand (`workflow_dispatch`), as the CI budget asks of
  anything heavy. Until a release is published, an install has nothing to download.

## What this leaves for later

- Rotating and revoking the key in one click, and keeping each SSH session in the audit trail.
- A token per server for its agent, instead of the one agent token every server shares today.
- Signed releases and staged agent updates (`specs/tla/AgentUpdate.tla`).
