// What a token reaches and how long it lasts, in the CLI's words (`weft tokens`), so the page and the terminal say
// the same.

import type { Token } from "@weft/sdk";

const DAY_MS = 86_400_000;

/** How many projects a client reads are named; the rest are counted. */
const NAMED = 3;

/** The projects a client reads; those it was let read that are gone are not among them. */
function readBy(projects: readonly string[] | undefined): string {
  if (!projects) return "every project";
  if (projects.length === 0) return "no project any more";
  if (projects.length === 1) return projects[0]!;
  const more = projects.length - NAMED;
  if (more > 0) return `${projects.slice(0, NAMED).join(", ")} and ${more} more`;
  return `${projects.slice(0, -1).join(", ")} and ${projects.at(-1)}`;
}

/** `previews of shop`, `shop, production included`, `shop and blog, to read alone`, or everything for a person's own. */
export function reaches(token: Token): string {
  if (token.access === "read") return `${readBy(token.reads)}, to read alone`;
  if (!token.project) return "everything its person may do";
  return token.reach === "production" ? `${token.project}, production included` : `previews of ${token.project}`;
}

/** `for 7 more days`, `stopped`, or for as long as its person is on the team. */
export function stops(token: Token, now = Date.now()): string {
  if (token.expires_at === undefined) return "while its person is a member";
  if (token.expires_at <= now) return "stopped";
  const days = Math.ceil((token.expires_at - now) / DAY_MS);
  return days === 1 ? "for 1 more day" : `for ${days} more days`;
}
