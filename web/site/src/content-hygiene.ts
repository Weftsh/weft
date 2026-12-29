// /server-hygiene copy. Kept beside content.ts so that file stays under the line limit.
// Paths are literals (not imported from content.ts) so this module does not form an import cycle.
// What each check reads is `bins/agent/src/hygiene_collect.rs`, and what is said of it `crates/domain/src/hygiene.rs`.

export const HYGIENE = {
  eyebrow: "Server hygiene",
  headline: "Is your server patched? Weft reads its files and tells you.",
  lead: "While it is idle, weft-agent reads a few files on your server and says what it found. It changes nothing, it starts no program there, and no deploy waits for it.",
  terminalTitle: "Two servers, as Weft lists them",
  boundaryLink: "What Weft does not claim →",
  checksTitle: "Eight checks, and the file behind each",
  checksLead:
    "Where the files behind updates, SSH passwords or the firewall cannot be read, Weft says so by name. It never takes silence for good news.",
  columns: { check: "Check", reads: "What it reads", says: "What Weft says" },
  checks: [
    {
      check: "Security updates",
      file: "/var/lib/update-notifier/updates-available",
      more: "Ubuntu keeps it. It counts only while apt's package lists are at most three days old. Debian has no such file, so there it is not known.",
      says: "2 security updates",
    },
    {
      check: "Updates that install themselves",
      file: "/etc/apt/apt.conf.d",
      more: "And whether unattended-upgrades and its timer are in place.",
      says: "unattended-upgrades inactive",
    },
    {
      check: "A restart waiting",
      file: "/var/run/reboot-required",
      more: "A new kernel or library leaves it there until the server restarts.",
      says: "reboot required",
    },
    {
      check: "SSH passwords",
      file: "/etc/ssh/sshd_config",
      more: "And the files it includes, in the order sshd reads them: whether anyone can sign in with a password.",
      says: "SSH passwords on",
    },
    {
      check: "Firewall",
      file: "/etc/ufw/ufw.conf",
      more: "Or Weft's own table, in /etc/weft/firewall.nft. The files, not the rules the kernel has loaded.",
      says: "no firewall configured",
    },
    {
      check: "Disk space",
      file: "",
      more: "The disk Weft's data is on: how much of its space and its inodes is used, against the share weft-agent keeps free.",
      says: "disk 84% full",
    },
    {
      check: "HTTPS certificates",
      file: "",
      more: "The certificates the server's own router serves, once one has under 14 days left.",
      says: "a TLS certificate expires in 9 days",
    },
    {
      check: "Weft itself",
      file: "",
      more: "The release installed, against the one the control plane names.",
      says: "version drift",
    },
  ],
  seenTitle: "Where you see it",
  /** What a person types and what an agent calls, for the sentence server-hygiene.astro says with them. */
  seenBy: { command: "weft servers list", tool: "list_servers" },
  seenFresh: "A report more than two hours old is left out, never shown as if it were still true.",
  jsonTitle: "The same report, as a script reads it",
  boundaryTitle: "What Weft does not claim",
  boundaryLead:
    "You keep root. You own your server's security. Weft reads a few files and says what it found, nothing more.",
  doesNot: [
    "0-day protection or exploit defence",
    "Endpoint detection and response (EDR)",
    "Intrusion detection or vulnerability scanning",
    "Automatic OS patching on your behalf",
    "Managed-security or compliance guarantees",
  ],
  faqTitle: "Hygiene questions",
  faq: [
    {
      q: "Does this slow down deploys?",
      a: "No. It runs only while the agent has no job in hand, and the report goes to the control plane on a call of its own.",
    },
    {
      q: "Does Weft install updates for me?",
      a: "Not on a server you bring: Weft reads whether unattended-upgrades is on and whether updates are pending, and you decide what to install. A server Weft makes in your cloud account starts with unattended-upgrades on.",
    },
    {
      q: "When does a server read ok?",
      a: "Once security updates, automatic updates, SSH passwords and the firewall have all been read and are all good, and no other check found something.",
    },
  ],
  final: "Find out what your server is missing",
  finalNote: "Open code under FSL-1.1-ALv2 · you keep root",
} as const;
