// The Access tab's rows in words: who a project's previews let in, whether share links are on, and how many bypass
// tokens open them. Production's are the CLI's (`weft access show`), so both say the same.

import { describeGrantee } from "./grantees.ts";

/** How a policy names "anyone with a share link"; the tab gives it a row of its own. */
export const SHARE_LINKS = "share-links";

/** Who the policy lets into previews, each in words, share links aside. */
export function previewsOpenTo(allowed: readonly string[]): readonly string[] {
  const who = allowed.filter((one) => one !== SHARE_LINKS).map(describeGrantee);
  return who.length ? who : ["Nobody but bypass tokens"];
}

export function production(protect: boolean): string {
  return protect ? "Production asks for sign-in too, and lets in the same people." : "Production is public.";
}

export function shareLinks(on: boolean): string {
  return on
    ? "On: a link opens a branch's preview for anyone who has it, until it runs out."
    : "Off: nobody without GitHub can open its previews.";
}

export function bypassTokens(count: number): string {
  if (count === 0) return "None yet. CI, Playwright and agents open protected previews with one, in a header.";
  return `${count === 1 ? "One opens" : `${count} open`} protected previews from CI, Playwright or agents.`;
}
