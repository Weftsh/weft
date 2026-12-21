// /server-hygiene copy. Kept beside content.ts so that file stays under the line limit.
// Paths are literals (not imported from content.ts) so this module does not form an import cycle.

export const HYGIENE = {
  eyebrow: "Server hygiene",
  headline: "Patch status and host posture on servers you own.",
  lead: "weft-agent runs seven read-only, file-only probes during idle house-keeping. Nothing shells out to apt, systemctl, sshd or ufw. Nothing blocks a deploy. The report shows up in the dashboard, the CLI and MCP.",
  probesTitle: "Seven read-only host probes",
  probesLead:
    "Each check reads files on the host and degrades to unknown when a file is missing. Collection runs only while the agent is idle — never from sync, claim or post-build.",
  probes: [
    {
      title: "Pending OS & security updates",
      body: "Reads Ubuntu's update-notifier file at /var/lib/update-notifier/updates-available.",
    },
    {
      title: "Automatic security patching config",
      body: "Reads unattended-upgrades apt configuration files for whether automatic security updates are on.",
    },
    {
      title: "Reboot-required status",
      body: "Checks whether /var/run/reboot-required is present after a kernel or library update.",
    },
    {
      title: "SSH posture",
      body: "Parses sshd_config for posture such as root login and password authentication.",
    },
    {
      title: "Firewall posture",
      body: "Parses ufw.conf for whether the firewall is enabled or disabled.",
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
      body: "Each server row carries a Server Hygiene & Patch Status card with standing and the facts that need attention.",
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
    "Whether unattended-upgrades is configured",
    "Whether a reboot is required",
    "SSH and firewall posture from their config files",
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
      a: "No. Weft reads whether unattended-upgrades is configured and whether updates are pending. You decide what to install on your server.",
    },
    {
      q: "What if a probe file is missing?",
      a: "That check is reported as unknown. The rest of the report still lands. Nothing invents a green status.",
    },
  ],
  final: "See posture on the servers you already own",
  finalNote: "Open code under FSL-1.1-ALv2 · you keep root",
  related: {
    docs: "Read the Weft guide →",
    move: "Moving from Vercel? →",
  },
} as const;
