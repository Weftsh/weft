// What the Domains tab says of a custom domain's DNS (decision 0064), in the CLI's words.

import type { Domain } from "@weft/sdk";

/** Said once a domain is added: where its record goes, or why it has none yet. */
export function added(project: string, domain: Domain): string {
  const zone = domain.records?.[0]?.zone;
  return zone
    ? `Added ${domain.domain}. Make the record below at the DNS provider for ${zone}: production answers on ${domain.domain} once it resolves.`
    : `Added ${domain.domain}. ${project} runs on no server yet, so there is no address to point ${domain.domain} at: its row says which record to make once it does.`;
}

/** Said in the row of a domain that has no record yet. */
export const waiting = (project: string): string => `Once ${project} runs on a server, this says which DNS record to make.`;

/** Where a domain's records go. */
export const where = (domain: Domain): string =>
  `Make ${domain.records?.length === 1 ? "this record" : "these records"} at the DNS provider for ${domain.records?.[0]?.zone ?? domain.domain}`;
