// What the Domains tab says of a custom domain's DNS (decisions 0064 and 0098), in the CLI's words.

import type { Domain } from "@weft/sdk";
import type { Tone } from "@weft/ui";

/** Said once a domain is added: where its record goes, or why it has none yet. */
export function added(project: string, domain: Domain): string {
  const zone = domain.records?.[0]?.zone;
  return zone
    ? `Added ${domain.domain}. Make the record below at the DNS provider for ${zone}: production answers on ${domain.domain} once it resolves.`
    : `Added ${domain.domain}. ${project} runs on no server yet, so there is no address to point ${domain.domain} at: its row says which record to make once it does.`;
}

/** Said in place of a private project's domains (decision 0167), as the control plane refuses one. */
export const noDomainWhilePrivate = (project: string): string =>
  `${project} is private: it has no public address, so it can have no domain. The projects in its networks reach it at \`http://${project}.internal\`. To give it a domain, make it public first: \`weft access private ${project} off\`.`;

/** Said in the row of a domain that has no record yet. */
export const waiting = (project: string): string =>
  `Once ${project} runs on a server, this says which DNS record to make.`;

/** Where a domain's records go. */
export const where = (domain: Domain): string =>
  `Make ${domain.records?.length === 1 ? "this record" : "these records"} at the DNS provider for ${domain.records?.[0]?.zone ?? domain.domain}`;

/** Where a domain stands, as a badge and, unless it is live, the sentence the CLI prints under its table. */
export interface Standing {
  readonly badge: string;
  readonly tone: Tone;
  readonly said?: string;
}

/** Where `domain` stands, where the control plane checked it. */
export function standing(domain: Domain): Standing | undefined {
  const detail = domain.status_detail ?? "";
  switch (domain.status) {
    case "waiting":
      return {
        badge: "Waiting for DNS",
        tone: "neutral",
        said: "DNS has no record for it yet: make the record shown.",
      };
    case "elsewhere":
      return {
        badge: "Points elsewhere",
        tone: "busy",
        said: `It points at ${detail}: change it to the record shown.`,
      };
    case "certificate":
      return {
        badge: "No certificate yet",
        tone: "busy",
        said: `It points at production; its certificate is not served yet (${detail}).`,
      };
    case "live":
      return { badge: "Live", tone: "good" };
    case "http":
      return {
        badge: "Live over HTTP",
        tone: "good",
        said: "Live over HTTP: it points at production, and no public authority issues certificates for its name.",
      };
    case "unchecked":
      return { badge: "Not checked", tone: "neutral", said: `Not checked: DNS did not answer (${detail}).` };
    case "cloudflare":
      return detail
        ? {
            badge: "Through Cloudflare",
            tone: "busy",
            said: `Through Cloudflare: it resolves to Cloudflare, which Weft cannot see past, and production serves no certificate for it yet (${detail}): Cloudflare's Full (strict) mode needs one, so turn the proxy off until it is live.`,
          }
        : {
            badge: "Through Cloudflare",
            tone: "good",
            said: "Through Cloudflare: it resolves to Cloudflare, which Weft cannot see past, and production serves a valid certificate for it, as Cloudflare's Full (strict) mode needs.",
          };
    default:
      return undefined;
  }
}
