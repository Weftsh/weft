// What a token reaches and how long it lasts, in the CLI's words (`weft tokens`), so the page and the terminal say
// the same.

import type { Token } from "@weft/sdk";

const DAY_MS = 86_400_000;

/** `previews of shop`, `shop, production included`, or everything for a person's own token. */
export function reaches(token: Token): string {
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
