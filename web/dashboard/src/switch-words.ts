// The switch from Vercel to Weft after an import, step by step, as `weft import vercel` says it (decision 0098):
// deploy production first where it runs nowhere, then each domain's record, said against where DNS points it now.
// Nothing is changed at the owner's DNS provider: they make each record. Code is between backticks, for `Words`.

import type { Domain, ImportReport } from "@weft/sdk";

/** "`CNAME www storefront.weft.sh` at the DNS provider for storefront.com", or when its record will be known. */
function record(project: string, domain: Domain): string {
  const records = domain.records ?? [];
  const zone = records[0]?.zone;
  if (!zone) return `its record once ${project} runs on a server (its Domains tab shows it then)`;
  return `${records.map((r) => `\`${r.type} ${r.name} ${r.value}\``).join(" and ")} at the DNS provider for ${zone}`;
}

function step(project: string, domain: Domain): string {
  const d = domain.domain;
  const why = domain.status_detail ?? "";
  switch (domain.status) {
    case "elsewhere":
      return `${d} points at ${why}: make it ${record(project, domain)}.`;
    case "waiting":
      return `${d} has no record yet: make ${record(project, domain)}.`;
    case "certificate":
      return `${d} points here already; its certificate is not served yet (${why}).`;
    case "live":
      return `${d} points here already, and is live.`;
    case "http":
      return `${d} points here already, and is live over HTTP.`;
    case "unchecked":
      return `${d}: DNS did not answer (${why}); make ${record(project, domain)}.`;
    case "cloudflare":
      return `${d} resolves to Cloudflare, which Weft cannot see past: make ${record(project, domain)}, with Cloudflare's proxy off until it is live.`;
    default:
      return `${d}: make ${record(project, domain)}.`;
  }
}

/**
 * The steps, in order; none when the import added no domain. Where production serves something already, no command is
 * named: `weft deploy` puts the production branch in the place of a folder's deploy or a promoted preview.
 */
export function switchSteps(report: ImportReport): string[] {
  const name = report.project.name;
  const switching = report.switch ?? [];
  if (switching.length === 0) return [];
  const deploy = !report.project.production
    ? [`Deploy production first, so it answers once DNS points here: \`weft deploy ${name}\``]
    : report.variables.length > 0
      ? ["Deploy again, so production has the variables imported."]
      : [];
  return [...deploy, ...switching.map((domain) => step(name, domain))];
}

/** What follows the steps while a domain is not live yet. */
export function switchClosing(report: ImportReport): string | undefined {
  const waiting = (report.switch ?? []).some((d) => d.status !== "live" && d.status !== "http");
  return waiting
    ? "Weft takes each domain's certificate as soon as its record resolves, and its Domains tab says when each is live."
    : undefined;
}

/** What follows the link that opens the project. With steps to follow, the first says how to deploy it. */
export function afterOpen(report: ImportReport): string {
  if ((report.switch ?? []).length > 0) return ".";
  if (!report.project.production) return ` to deploy it, or run \`weft deploy ${report.project.name}\`.`;
  return report.variables.length > 0 ? " and deploy production again, so it has the variables imported." : ".";
}
