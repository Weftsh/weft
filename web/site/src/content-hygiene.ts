// /server-hygiene copy. Kept beside content.ts so that file stays under the line limit.
// Paths are literals (not imported from content.ts) so this module does not form an import cycle.

export const HYGIENE = {
  eyebrow: "Server hygiene",
  headline: "Patch status and host posture on servers you own.",
  lead: "weft-agent runs seven read-only, file-only probes during idle house-keeping. Nothing shells out to apt, systemctl, sshd or ufw. Nothing blocks a deploy. The report shows up in the dashboard, the CLI and MCP.",
  probesTitle: "Seven read-only host probes",
  probesLead:
    "Each check reads files on the host. One whose file is missing, stale or closed to the agent is said to be unknown, by name. Collection runs only while the agent is idle — never from sync, claim or post-build.",
  probes: [
    {
      title: "Pending OS & security updates",
      body: "Reads the counts Ubuntu's update-notifier keeps at /var/lib/update-notifier/updates-available, while apt's package lists are at most three days old. Debian keeps no such file, so patch status is unknown there.",
    },
    {
      title: "Automatic security patching config",
      body: "Reads apt's configuration, and whether unattended-upgrades and its timer are in place, for whether updates install by themselves.",
    },
    {
      title: "Reboot-required status",
      body: "Checks whether /var/run/reboot-required is present after a kernel or library update.",
    },
    {
      title: "SSH posture",
      body: "Reads sshd_config and the files it includes, in the order sshd does, for whether anyone can sign in with a password.",
    },
    {
      title: "Firewall posture",
      body: "Reads whether ufw is enabled, or Weft's own firewall table is configured. It reads the files, not the rules the kernel has loaded.",
    },
    {
      title: "TLS certificate expiry",
      body: "Checks remaining days on the host TLS certificates the router serves.",
    },
    {
      title: "Agent & runtime version drift",
      body: "Compares the installed release symlink against the target Weft release version.",
    },
  ],
  surfacesTitle: "Where you see it",
  surfacesLead:
    "The agent posts a HygieneReport to the control plane. Fresh reports (within two hours) enrich servers.list, so every surface that lists servers can show posture at a glance.",
  surfaces: [
    {
      title: "Dashboard",
      body: "Each server row carries a Server Hygiene & Patch Status card: its standing, what needs attention, and what could not be read.",
    },
    {
      title: "CLI",
      body: "weft servers list (and diagnose) include hygiene when a fresh report exists.",
    },
    {
      title: "MCP",
      body: "servers.list returns the same shape, so coding agents can read host patch and hygiene posture.",
    },
  ],
  boundaryTitle: "What Weft checks vs. what Weft does not claim",
  boundaryLead:
    "You keep root. You own your server's security. Weft gives clean visibility into basic host hygiene — nothing more.",
  checks: [
    "Pending OS and security updates from update-notifier",
    "Whether unattended-upgrades is on",
    "Whether a reboot is required",
    "Whether SSH takes passwords and a firewall is configured, from their files",
    "TLS certificate days remaining",
    "Weft agent and runtime version drift",
  ],
  doesNot: [
    "0-day protection or exploit defence",
    "EDR or endpoint detection and response",
    "Intrusion detection or vulnerability scanning",
    "Automatic OS patching on your behalf",
    "Managed-security or compliance guarantees",
  ],
  howTitle: "How the report moves",
  how: [
    {
      title: "Idle house-keeping only",
      body: "Probes run when no job is in progress. Zero host subprocesses — file reads alone.",
    },
    {
      title: "POST /v1/agent/hygiene",
      body: "The agent sends a structured HygieneReport. Heartbeat and claim paths stay unchanged.",
    },
    {
      title: "Two-hour freshness",
      body: "servers.list only includes hygiene while the report is fresh; stale posture is omitted, not guessed.",
    },
  ],
  faqTitle: "Hygiene questions",
  faq: [
    {
      q: "Does this slow down deploys?",
      a: "No. Collection runs from idle house-keeping only, never from sync, claim or post-build, and never blocks a deploy.",
    },
    {
      q: "Does Weft install updates for me?",
      a: "Not on a server you bring: Weft reads whether unattended-upgrades is on and whether updates are pending, and you decide what to install. A server Weft makes in your cloud account starts with unattended-upgrades on.",
    },
    {
      q: "What if a probe file is missing?",
      a: "That check is reported as unknown, by name, and the rest of the report still lands. A server reads ok only once patch status, unattended-upgrades, SSH passwords and firewall are all known and good.",
    },
  ],
  final: "See posture on the servers you already own",
  finalNote: "Open code under FSL-1.1-ALv2 · you keep root",
  related: {
    docs: "Read the Weft guide →",
    move: "Moving from Vercel? →",
  },
} as const;

/** One server's hygiene as `servers.list` answers it (`HygieneView` in docs/openapi.json, which a scenario holds it to). */
export const HYGIENE_SAMPLE = {
  checked_at: 1734825600000,
  standing: "attention",
  summary: "2 security updates, reboot required",
  security_updates_pending: 2,
  updates_pending: 5,
  reboot_required: true,
  unattended_upgrades: "active",
  ssh_password_auth: false,
  firewall_active: true,
  tls_cert_expires_in_days: 47,
  agent_version: "0.2.0",
  runtime_version: "0.2.0",
  target_version: "0.2.0",
  version_drift: false,
} as const;
