"use client";

// Server Hygiene & Patch Status (decision 0212): informational posture on a server the team owns.
// You own your server's security — Weft does not promise 0-day protection, EDR, or managed security.

import type { Hygiene, Server } from "@weft/sdk";
import { Badge, type Tone } from "@weft/ui";

const TONES: Record<string, Tone> = {
  ok: "good",
  attention: "busy",
  unknown: "neutral",
};

function line(hygiene: Hygiene): string {
  if (hygiene.standing === "unknown") return "no posture checks reported";
  const parts: string[] = [];
  if (hygiene.security_updates_pending != null) {
    const n = hygiene.security_updates_pending;
    parts.push(n === 1 ? "1 security update" : `${n} security updates`);
  }
  if (hygiene.reboot_required) parts.push("reboot required");
  if (hygiene.ssh_password_auth) parts.push("SSH passwords on");
  if (hygiene.firewall_active === false) parts.push("firewall off");
  if (hygiene.tls_cert_expires_in_days != null && hygiene.tls_cert_expires_in_days < 14) {
    parts.push(`TLS ${hygiene.tls_cert_expires_in_days}d`);
  }
  if (hygiene.version_drift) parts.push("version drift");
  if (hygiene.unattended_upgrades === "inactive") parts.push("unattended-upgrades inactive");
  if (hygiene.cve_summary != null && hygiene.cve_summary.findings > 0) {
    const n = hygiene.cve_summary.findings;
    parts.push(n === 1 ? "1 CVE finding" : `${n} CVE findings`);
  }
  return parts.length ? parts.join(" · ") : "checks look clear";
}

export function ServerHygiene({ server }: { server: Server }) {
  const hygiene = server.hygiene;
  if (!hygiene) return null;
  const tone = TONES[hygiene.standing] ?? "neutral";
  return (
    <section role="region" aria-label="Server Hygiene & Patch Status" className="grid gap-1.5">
      <p className="flex flex-wrap items-center gap-2 text-sm">
        <span className="font-medium">Server Hygiene & Patch Status</span>
        <Badge tone={tone}>{hygiene.standing}</Badge>
      </p>
      <p className="text-xs text-muted-foreground">{line(hygiene)}</p>
      <p className="text-xs text-muted-foreground">
        You own your server&apos;s security. These checks are informational — not 0-day protection, EDR, or managed
        security.
      </p>
    </section>
  );
}
